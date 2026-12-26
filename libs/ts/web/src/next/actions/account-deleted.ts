"use server";

import { host } from "@host";
import { cookies } from "next/headers";

import { verifyDeletedProof } from "../../server/account-deleted-proof";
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

// Signing out takes no gate, but only clears a session that belongs to the deleted account
// (or finishes an already-cleared deleted-account refresh). Never touches cookies for a live replacement session.
export async function continueAfterDeletionAction(
  expectedViewerId?: string,
  deletedProof?: string,
): Promise<ActionResult<void, "web.account.profile.saved.viewerChanged">> {
  const store = await cookies();
  const session = Object.fromEntries(
    store.getAll().map(({ name, value }) => [name, value]),
  );
  const viewerChanged: ActionResult<
    void,
    "web.account.profile.saved.viewerChanged"
  > = {
    ok: false,
    code: "viewer.changed",
    detail: "Your signed-in account changed. Reload the page to continue.",
    messageKey: "web.account.profile.saved.viewerChanged",
  };
  const viewer = await getViewer();
  if (viewer) {
    if (expectedViewerId && viewer.userId !== expectedViewerId) {
      return viewerChanged;
    }
    const deleted = await isDeletedSignIn();
    const stillMatchesProof =
      !deleted && verifyDeletedProof(viewer.userId, session, deletedProof);
    if (!deleted && !stillMatchesProof) {
      return viewerChanged;
    }
    store.set(clearCookie(accountDeletedCookie));
    store.set(clearCookie(accountDeletedOtherCookie));
    const { cookies: changes } = await signOutChanges(session);
    for (const change of changes) store.set(change);
    return { ok: true, value: undefined };
  }
  if (!store.has(accountDeletedOtherCookie)) {
    return viewerChanged;
  }
  store.set(clearCookie(accountDeletedCookie));
  store.set(clearCookie(accountDeletedOtherCookie));
  return { ok: true, value: undefined };
}
