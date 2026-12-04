"use server";

import { signOutAction } from "./shell";
import {
  authAccess,
  readAuthPreamble,
  type AuthState,
} from "../auth/auth-action";

export async function continueAfterDeletionAction(): Promise<AuthState> {
  if (await readAuthPreamble(() => authAccess("account_deleted")))
    await signOutAction();
  return { ok: false, code: "unavailable" };
}
