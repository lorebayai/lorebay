"use server";

import { host } from "@host";
import { cookies } from "next/headers";
import { redirect, RedirectType } from "next/navigation";
import { getTranslations } from "next-intl/server";
import { z } from "zod";

import { requestAddress } from "../../server/address";
import { WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { sessionRefusalAddress } from "../../server/session";
import { cookieChange, recoveryCookie } from "../../server/session-cookie";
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
import { endedRecovery } from "../auth/recovery-refusals";
import { submissionKey } from "../auth/setup-link-submission";

/** A save's answer, with the key to send again while its outcome is unknown. */
export type NewPasswordResult = AuthState<AuthFlow> & { key?: string };

export async function newPasswordAction(
  previous: NewPasswordResult | null,
  form: FormData,
): Promise<NewPasswordResult> {
  const mode = await readAuthPreamble(async () => {
    if (await authAccess("new_password", true))
      return (await readDiscovery()).capabilities.flow_modes.recovery;
  });
  if (!mode) return { ok: false, code: "unavailable", key: previous?.key };
  const t = await getTranslations();
  const input = z
    .object({
      password:
        mode === "run" ? newPasswordInput : hostedPassword(host.passwordRule),
      confirm: z.string(),
    })
    .refine(({ password, confirm }) => password === confirm, {
      path: ["confirm"],
      error: t("web.account.newPassword.mismatch"),
    })
    .safeParse({
      password: formText(form, "password") ?? "",
      confirm: formText(form, "confirm") ?? "",
    });
  if (!input.success)
    return { ...validationFailure(input.error), key: previous?.key };
  const recoveryReference = await host.auth.readRecoveryReference(
    await readCookies(),
  );
  if (!recoveryReference) {
    await expireRecovery();
    return { ok: false, code: "session.fresh_sign_in_required" };
  }
  const { password } = input.data;
  // Only the client knows whether the state's key went with this password.
  const key = submissionKey(form);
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
  if (result.ok) return result;
  // The change may still happen, so the client gets the key to repeat it unchanged.
  if (
    result.code === "unavailable" ||
    result.code === "idempotency.in_progress"
  )
    return {
      ...result,
      detail: t("web.account.newPassword.unconfirmed"),
      key,
    };
  if (endedRecovery.has(result.code)) {
    await expireRecovery();
    return result;
  }
  const address = sessionRefusalAddress(
    host.bases,
    new WebApiError(401, result.code, "problem"),
    await requestAddress(),
  );
  if (!address) return result;
  // The second step comes back here, with the same session and reference.
  if (result.code !== "session.second_step_required") {
    const store = await cookies();
    for (const change of host.session.clear(await readCookies()).cookies)
      store.set(change);
  }
  redirect(address.href, RedirectType.replace);
}

async function expireRecovery() {
  (await cookies()).set(cookieChange(recoveryCookie, "", 0));
}
