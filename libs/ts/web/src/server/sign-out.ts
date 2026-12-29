import "server-only";

import { host } from "@host";

import { sessionRevisionCookie } from "../live/session-revision";
import { clearDeletedNotice } from "./deleted-notice";
import { clearFreshChallenge, freshReturnCookie } from "./fresh-challenge";
import { forgetRecovery } from "./held-recovery";
import {
  cookieChange,
  recoveryCookie,
  tenantCookie,
  type CookieChanges,
  type SessionCookies,
} from "./session-cookie";

/** Revokes this browser's session when reachable and returns every cookie to clear. */
export async function signOutChanges(
  session: SessionCookies,
): Promise<CookieChanges> {
  let changes;
  try {
    changes = await host.auth.signOut(session);
  } catch {
    changes = host.session.clear(session);
  }
  return {
    headers: changes.headers,
    cookies: [
      ...changes.cookies,
      cookieChange(sessionRevisionCookie, "", 0),
      ...forgetRecovery(session),
      clearFreshChallenge(),
      freshReturnCookie(undefined),
      clearDeletedNotice(),
      cookieChange(recoveryCookie, "", 0),
      cookieChange(tenantCookie, "", 0),
    ],
  };
}
