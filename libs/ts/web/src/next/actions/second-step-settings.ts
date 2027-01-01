"use server";

import { host } from "@host";
import { z } from "zod";

import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import type { SecondStepRefusalKind } from "../../server/auth";
import { WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { opaqueCode } from "../auth/auth-action";
import { answerAction } from "./answer-action";

export type SecondStepChange =
  { change: "start" } | { change: "finish" | "new" | "off"; code: string };

export type SecondStepSettingsResult = ActionResult<
  | {
      kind: "set_up";
      secret: string;
      uri: string;
      backupCodesOffered?: boolean;
    }
  | { kind: "done"; codes?: readonly string[] }
> & {
  nothingRan?: boolean;
  storeRefused?: boolean;
  reason?: SecondStepRefusalKind;
  retryAt?: string;
};

const viewer = z.string().min(1);
const settingsInput = z.discriminatedUnion("change", [
  z.strictObject({ viewerId: viewer, change: z.literal("start") }),
  z.strictObject({
    viewerId: viewer,
    change: z.enum(["finish", "new", "off"]),
    code: opaqueCode,
  }),
]);

function runChange(input: SecondStepChange) {
  if (input.change === "start")
    return host.auth.setUpSecondStep({ step: "start" });
  if (input.change === "finish")
    return host.auth.setUpSecondStep({ code: input.code });
  const code = { code: input.code, backup: false };
  return input.change === "new"
    ? host.auth.newBackupCodes(code)
    : host.auth.turnOffSecondStep(code);
}

export async function secondStepSettingsAction(
  raw: SecondStepChange & { viewerId: string },
): Promise<SecondStepSettingsResult> {
  const parsed = settingsInput.safeParse(raw);
  if (!parsed.success)
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.account.security.twoStep.enterCode",
    };
  let ran = false;
  let refusalKey:
    | "web.account.profile.saved.viewerChanged"
    | "web.account.security.twoStep.unavailable"
    | undefined;
  const result = await answerAction(
    async () => {
      if (
        (await requireViewer(await requestAddress())).userId !==
        parsed.data.viewerId
      ) {
        refusalKey = "web.account.profile.saved.viewerChanged";
        throw new WebApiError(409, "viewer.changed", "problem");
      }
      const [access, released, discovery] = await Promise.all([
        gate("settings_security"),
        readReleasedSurfaces(),
        readDiscovery(),
      ]);
      if (
        access.kind !== "open" ||
        !isReleased("sign_in_security", released) ||
        !isReleased("second_step", released) ||
        !discovery.capabilities.account.includes("second_step")
      ) {
        refusalKey = "web.account.security.twoStep.unavailable";
        throw new WebApiError(501, "server.feature_unsupported", "problem");
      }
      ran = true;
      return runChange(parsed.data);
    },
    { messageKey: "web.account.security.twoStep.failed" },
  );

  if (!result.ok)
    return {
      ok: false,
      code: result.code,
      detail: result.detail,
      messageKey: refusalKey ?? result.messageKey,
      nothingRan: !ran,
    };
  const answer = result.value;
  switch (answer.kind) {
    case "refused":
      return {
        ok: false,
        code: answer.code,
        detail: answer.sentence,
        storeRefused: true,
        ...(answer.reason !== undefined && { reason: answer.reason }),
        ...(answer.retryAt !== undefined && { retryAt: answer.retryAt }),
      };
    case "set_up":
      return { ok: true, value: answer };
    case "done":
      return {
        ok: true,
        value: { kind: "done", codes: answer.backupCodes },
      };
  }
}
