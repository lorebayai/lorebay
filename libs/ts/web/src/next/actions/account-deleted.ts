"use server";

import { host } from "@host";
import { cookies } from "next/headers";

import {
  accountDeletedCookiePath,
  accountDeletedOtherCookie,
} from "../../server/address";
import { signOutChanges } from "../../server/sign-out";
import type { ActionResult } from "../../shell/action-result";

// Signing out takes no gate: it clears the session cookies whatever the release draws,
// then lets the page show the signed-out completion state.
export async function continueAfterDeletionAction(): Promise<ActionResult> {
  const store = await cookies();
  store.set({
    name: accountDeletedOtherCookie,
    value: "",
    httpOnly: true,
    sameSite: "lax",
    path: accountDeletedCookiePath(host.bases.web),
    maxAge: 0,
  });
  const session = Object.fromEntries(
    store.getAll().map(({ name, value }) => [name, value]),
  );
  const { cookies: changes } = await signOutChanges(session);
  for (const change of changes) store.set(change);
  return { ok: true, value: undefined };
}
