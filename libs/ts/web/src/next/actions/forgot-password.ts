"use server";

import { host } from "@host";
import { z } from "zod";

import { readAccountDiscovery } from "../../server/discovery";
import { emailInput } from "../../views/account/accounts/sign-up/account-validation";
import {
  authAccess,
  formText,
  localAuthAction,
  opaqueCode,
  readAuthPreamble,
  validationFailure,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

type Draft = { email?: string };
export type RecoveryResult = AuthState<AuthFlow, Draft> & {
  receipt?: boolean;
  resend?: "sent" | "failed";
};

export async function forgotPasswordAction(
  next: string | undefined,
  previous: RecoveryResult | null,
  form: FormData,
): Promise<RecoveryResult> {
  const draft = { email: formText(form, "email") ?? previous?.draft?.email };
  const discovery = await readAuthPreamble(async () => {
    if (await authAccess("forgot_password")) return readAccountDiscovery();
  });
  if (!discovery)
    return {
      ok: false,
      code: "unavailable",
      draft,
      receipt: previous?.receipt,
      resend: previous?.receipt ? "failed" : undefined,
    };
  const { capabilities } = discovery;
  const mode = capabilities.flow_modes.recovery;
  const check = opaqueCode.optional().safeParse(formText(form, "botCheck"));
  if (!check.success || (capabilities.bot_check && !check.data))
    return {
      ok: false,
      code: "bot_check.failed",
      draft,
      receipt: previous?.receipt,
      resend: previous?.receipt ? "failed" : undefined,
    };
  const botCheck =
    capabilities.bot_check && check.data ? { botCheck: check.data } : {};
  if (mode === "hosted")
    return localAuthAction(() =>
      host.auth.recover({ step: "hosted_start", ...botCheck }),
    );

  const input = z
    .object({ email: emailInput })
    .safeParse({ email: draft.email ?? "" });
  if (!input.success) return { ...validationFailure(input.error), draft };
  const result = await localAuthAction(
    () =>
      host.auth.recover({
        step: "request",
        email: input.data.email,
        ...botCheck,
      }),
    { receipt: { route: "forgot_password", next } },
  );
  return {
    ...result,
    draft,
    receipt:
      previous?.receipt || (result.ok && result.value.kind === "email_sent"),
    resend: previous?.receipt ? (result.ok ? "sent" : "failed") : undefined,
  };
}
