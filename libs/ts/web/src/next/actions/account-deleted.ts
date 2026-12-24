"use server";

import { signOutAction } from "./shell";
import type { AuthState } from "../auth/auth-action";

// Signing out takes no gate: it clears the cookies whatever the release draws.
export async function continueAfterDeletionAction(): Promise<AuthState> {
  return signOutAction();
}
