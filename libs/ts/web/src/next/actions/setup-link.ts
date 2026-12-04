"use server";

import { host } from "@host";

import { changePassword } from "../../api/accounts";
import { readDiscovery } from "../../server/discovery";
import { newPasswordInput } from "../../views/account/accounts/sign-up/account-validation";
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

export async function setupPasswordAction(
  code: string,
  _previous: AuthState<AuthFlow> | null,
  form: FormData,
): Promise<AuthState<AuthFlow>> {
  if (!(await readAuthPreamble(() => authAccess("setup_link"))))
    return { ok: false, code: "unavailable" };
  if (!opaqueCode.safeParse(code).success)
    return { ok: false, code: "setup_link.ended" };
  const discovery = await readAuthPreamble(readDiscovery);
  if (!discovery) return { ok: false, code: "unavailable" };
  const { capabilities } = discovery;
  const password =
    capabilities.flow_modes.recovery === "hosted"
      ? opaqueCode
      : newPasswordInput;
  const input = changePassword.input
    .extend({ code: opaqueCode, password })
    .safeParse({
      code,
      password: formText(form, "password") ?? "",
    });
  if (!input.success) return validationFailure(input.error);
  return localAuthAction(
    () => host.auth.recover({ step: "setup_password", ...input.data }),
    { device: true },
  );
}
