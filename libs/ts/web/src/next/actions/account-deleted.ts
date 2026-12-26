"use server";

import { host } from "@host";
import { cookies } from "next/headers";

import {
  accountDeletedCookie,
  accountDeletedCookiePath,
  accountDeletedOtherCookie,
} from "../../server/address";
import { isDeletedSignIn } from "../../server/gate";
import { getViewer } from "../../server/session";
import { signOutChanges } from "../../server/sign-out";
import type { ActionResult } from "../../shell/action-result";

function clearCookie(name: string) {
  return {
    name,
    value: "",
    httpOnly: true,
    sameSite: "lax" as const,
    path: accountDeletedCookiePath(host.bases.web),
    maxAge: 0,
  };
}

/** Clears the one-time completion cookie when it matches `completedAccountId`. */
export async function clearAccountDeletedDoneAction(
  completedAccountId: string,
): Promise<void> {
  if (!completedAccountId) return;
  const store = await cookies();
  if (store.get(accountDeletedCookie)?.value !== completedAccountId) return;
  store.set(clearCookie(accountDeletedCookie));
}

// Signing out takes no gate, but only clears a session that belongs to the deleted account
// (or finishes an already-cleared deleted-account refresh). Never revokes a live replacement session.
export async function continueAfterDeletionAction(
  expectedViewerId?: string,
): Promise<ActionResult<void, "web.account.profile.saved.viewerChanged">> {
  const store = await cookies();
  const hadOtherMarker = store.has(accountDeletedOtherCookie);
  store.set(clearCookie(accountDeletedCookie));
  store.set(clearCookie(accountDeletedOtherCookie));
  const viewer = await getViewer();
  const viewerChanged: ActionResult<
    void,
    "web.account.profile.saved.viewerChanged"
  > = {
    ok: false,
    code: "viewer.changed",
    detail: "Your signed-in account changed. Reload the page to continue.",
    messageKey: "web.account.profile.saved.viewerChanged",
  };
  if (viewer) {
    if (expectedViewerId && viewer.userId !== expectedViewerId) {
      return viewerChanged;
    }
    if (!(await isDeletedSignIn())) {
      return viewerChanged;
    }
    const session = Object.fromEntries(
      store.getAll().map(({ name, value }) => [name, value]),
    );
    const { cookies: changes } = await signOutChanges(session);
    for (const change of changes) store.set(change);
    return { ok: true, value: undefined };
  }
  if (!hadOtherMarker) {
    return viewerChanged;
  }
  return { ok: true, value: undefined };
}
