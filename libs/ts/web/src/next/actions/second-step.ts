"use server";

import { host } from "@host";
import { z } from "zod";

import { readDiscovery } from "../../server/discovery";
import {
  authAccess,
  formFields,
  formText,
  localAuthAction,
  opaqueCode,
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
  if (
    !(await authAccess("second_step", true)) ||
    !(await readDiscovery()).capabilities.account.includes("second_step")
  )
    return { ok: false, code: "unavailable" };

  if (formText(form, "intent") === "verify") {
    const input = verification.safeParse(formFields(form, ["code", "method"]));
    if (!input.success)
      return { ok: false, code: "validation.failed", detail: "Enter a code." };
    return localAuthAction(
      () =>
        host.auth.verifySecondStep({
          code: input.data.code,
          backup: input.data.method === "backup",
        }),
      { device: true, signedInNext: next },
    );
  }

  const setup =
    previous?.ok && previous.value.kind === "set_up"
      ? previous.value
      : previous?.setup;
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
