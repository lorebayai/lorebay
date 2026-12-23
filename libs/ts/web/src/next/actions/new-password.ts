"use server";

import { host } from "@host";
import { getTranslations } from "next-intl/server";
import { z } from "zod";

import { readDiscovery } from "../../server/discovery";
import {
  hostedPassword,
  newPasswordInput,
} from "../../views/account/accounts/sign-up/account-validation";
import {
  authAccess,
  formText,
  localAuthAction,
  readAuthPreamble,
  readCookies,
  validationFailure,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

export async function newPasswordAction(
  _previous: AuthState<AuthFlow> | null,
  form: FormData,
): Promise<AuthState<AuthFlow>> {
  const mode = await readAuthPreamble(async () => {
    if (await authAccess("new_password", true))
      return (await readDiscovery()).capabilities.flow_modes.recovery;
  });
  if (!mode) return { ok: false, code: "unavailable" };
  const t = await getTranslations();
  const input = z
    .object({
      password:
        mode === "run" ? newPasswordInput : hostedPassword(host.passwordRule),
      confirm: z.string(),
      key: z.uuidv7().optional().catch(undefined),
    })
    .refine(({ password, confirm }) => password === confirm, {
      path: ["confirm"],
      error: t("web.account.newPassword.mismatch"),
    })
    .safeParse({
      password: formText(form, "password") ?? "",
      confirm: formText(form, "confirm") ?? "",
      key: formText(form, "key"),
    });
  if (!input.success) return validationFailure(input.error);
  const recoveryReference = await host.auth.readRecoveryReference(
    await readCookies(),
  );
  if (!recoveryReference)
    return { ok: false, code: "session.fresh_sign_in_required" };
  const { password, key } = input.data;
  const result = await localAuthAction(
    () =>
      host.auth.recover({
        step: "new_password",
        password,
        recoveryReference,
        key,
      }),
    { device: true },
  );
  // The change may still happen, so only the same key may repeat this form.
  if (
    !result.ok &&
    (result.code === "unavailable" || result.code === "idempotency.in_progress")
  )
    return { ...result, detail: t("web.account.newPassword.unconfirmed") };
  return result;
}
