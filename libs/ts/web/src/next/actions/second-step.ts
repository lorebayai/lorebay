"use server";

import { host } from "@host";
import { redirect, RedirectType } from "next/navigation";
import { z } from "zod";

import { WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { entryAddress } from "../auth/account-entry";
import {
  authAccess,
  formFields,
  formText,
  localAuthAction,
  opaqueCode,
  readAuthPreamble,
  redirectAfterAuth,
  refused,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

type Setup = { kind: "set_up"; secret: string; uri: string };
type Codes = { kind: "backup_codes"; codes: readonly string[] };
export type SecondStepResult = AuthState<AuthFlow | Setup | Codes> & {
  setup?: Setup;
};

const verification = z.object({
  code: opaqueCode,
  method: z.enum(["authenticator", "backup"]),
});
const setupInput = z.discriminatedUnion("intent", [
  z.object({ intent: z.literal("start") }),
  z.object({ intent: z.literal("finish"), code: opaqueCode }),
]);

export async function secondStepAction(
  next: string | undefined,
  previous: SecondStepResult | null,
  form: FormData,
): Promise<SecondStepResult> {
  const setup =
    previous?.ok && previous.value.kind === "set_up"
      ? previous.value
      : previous?.setup;
  const allowed = await readAuthPreamble(
    async () =>
      (await authAccess("second_step", true)) &&
      (await readDiscovery()).capabilities.account.includes("second_step"),
  );
  if (!allowed) return { ok: false, code: "unavailable", setup };

  if (formText(form, "intent") === "verify") {
    const input = verification.safeParse(formFields(form, ["code", "method"]));
    if (!input.success)
      return { ok: false, code: "validation.failed", detail: "Enter a code." };
    return localAuthAction(
      () =>
        host.auth.verifySecondStep({
          code: input.data.code,
          backup: input.data.method === "backup",
          next,
        }),
      { device: true, keepSession: true, signedInNext: next },
    );
  }

  const input = setupInput.safeParse(formFields(form, ["intent", "code"]));
  if (!input.success)
    return {
      ok: false,
      code: "validation.failed",
      detail: "Enter a code.",
      setup,
    };

  let answer;
  try {
    answer = await host.auth.setUpSecondStep(
      input.data.intent === "start"
        ? { step: "start" }
        : { code: input.data.code },
    );
  } catch (error) {
    // The session lost its admission to the setup, so the page asks again what to draw.
    if (
      error instanceof WebApiError &&
      error.code === "session.second_step_required"
    )
      redirect(entryAddress("second_step", next), RedirectType.replace);
    return { ...refused(error), setup };
  }
  switch (answer.kind) {
    case "refused":
      return { ok: false, code: answer.code, detail: answer.sentence, setup };
    case "set_up":
      return {
        ok: true,
        value: { kind: "set_up", secret: answer.secret, uri: answer.uri },
      };
    case "done":
      if (answer.backupCodes?.length)
        return {
          ok: true,
          value: { kind: "backup_codes", codes: answer.backupCodes },
        };
      redirectAfterAuth(next);
  }
}
