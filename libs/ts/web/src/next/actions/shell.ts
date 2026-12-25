"use server";

import { host } from "@host";
import { cookies } from "next/headers";
import { redirect, RedirectType } from "next/navigation";

import { changeAppearance } from "../../api/accounts";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import {
  clearDeletedNotice,
  deletedCookie,
  parseDeletedNotice,
} from "../../server/deleted-notice";
import { clearFreshChallenge } from "../../server/fresh-challenge";
import { forgetRecovery } from "../../server/held-recovery";
import {
  cookieChange,
  recoveryCookie,
  tenantCookie,
} from "../../server/session-cookie";
import type { ActionResult } from "../../shell/action-result";
import { returnPath, signInAddress } from "../auth/auth-action";

export async function signOutAction(next?: unknown): Promise<never> {
  const store = await cookies();
  const session = Object.fromEntries(
    store.getAll().map(({ name, value }) => [name, value]),
  );
  let changes;
  try {
    changes = await host.auth.signOut(session);
  } catch {
    changes = host.session.clear(session);
  }
  // Next.js controls uncached POST action responses. Apply only cookies here, with cache headers for route handlers and the refresh proxy.
  for (const change of [...changes.cookies, ...forgetRecovery(session)])
    store.set(change);
  store.set(clearFreshChallenge());
  store.set(clearDeletedNotice());
  store.set(cookieChange(recoveryCookie, "", 0));
  store.set(tenantCookie, "", {
    maxAge: 0,
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    path: "/",
  });
  redirect(
    signInAddress(
      typeof next === "string" && returnPath(next) === next ? next : undefined,
    ).href,
    RedirectType.replace,
  );
}

/** Clears the one-time deletion notice matching `id`. */
export async function clearDeletedNoticeAction(id: string): Promise<void> {
  if (typeof id !== "string" || id.length === 0) return;
  const store = await cookies();
  const current = parseDeletedNotice(store.get(deletedCookie)?.value);
  if (!current || current.id !== id) return;
  store.set(clearDeletedNotice());
}

export async function saveSingleKeyShortcutsAction(
  on: boolean,
): Promise<ActionResult> {
  if (typeof on !== "boolean") return { ok: false, code: "rejected" };
  try {
    await call(
      changeAppearance,
      { single_key_shortcuts: on },
      { idempotencyKey: newIdempotencyKey() },
    );
  } catch (error) {
    return {
      ok: false,
      code: error instanceof WebApiError ? error.code : "unavailable",
    };
  }
  return { ok: true, value: undefined };
}
