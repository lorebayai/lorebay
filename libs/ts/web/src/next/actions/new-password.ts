"use server";

import { host } from "@host";
import { z } from "zod";

import { readDiscovery } from "../../server/discovery";
import { newPasswordInput } from "../../views/account/accounts/sign-up/account-validation";
import {
  authAccess,
  formText,
  localAuthAction,
  readAuthPreamble,
  validationFailure,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

export async function newPasswordAction(
  _previous: AuthState<AuthFlow> | null,
  form: FormData,
): Promise<AuthState<AuthFlow>> {
  const allowed = await readAuthPreamble(
    async () =>
      (await authAccess("new_password", true)) &&
      (await readDiscovery()).capabilities.flow_modes.recovery === "run",
  );
  if (!allowed) return { ok: false, code: "unavailable" };
  const input = z.object({ password: newPasswordInput }).safeParse({
    password: formText(form, "password") ?? "",
  });
  if (!input.success) return validationFailure(input.error);
  return localAuthAction(
    () => host.auth.recover({ step: "new_password", ...input.data }),
    { device: true },
  );
}
