"use server";

import { cookies } from "next/headers";

import { routePath } from "../../routes";
import { getViewer } from "../../server/session";
import { signOutChanges } from "../../server/sign-out";
import type { ActionResult } from "../../shell/action-result";

// Signing out takes no gate: it clears the cookies whatever the release draws,
// guarded against a changed viewer so another session isn't cleared by mistake.
export async function continueAfterDeletionAction(
  expectedViewerId?: string,
): Promise<ActionResult> {
  const store = await cookies();
  store.set({
    name: "lorebay-account-deleted-done",
    value: "",
    httpOnly: true,
    sameSite: "lax",
    path: routePath("account_deleted"),
    maxAge: 0,
  });
  if (expectedViewerId) {
    const viewer = await getViewer();
    if (viewer && viewer.userId !== expectedViewerId) {
      return {
        ok: false,
        code: "viewer.changed",
        detail: "Your signed-in account changed. Reload the page to continue.",
        messageKey: "web.account.profile.saved.viewerChanged",
      };
    }
  }
  const session = Object.fromEntries(
    store.getAll().map(({ name, value }) => [name, value]),
  );
  const { cookies: changes } = await signOutChanges(session);
  for (const change of changes) store.set(change);
  return { ok: true, value: undefined };
}
