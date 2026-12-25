"use server";

import { cookies } from "next/headers";
import { redirect, RedirectType } from "next/navigation";

import { changeAppearance } from "../../api/accounts";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import {
  clearDeletedNotice,
  deletedCookie,
  parseDeletedNotice,
} from "../../server/deleted-notice";
import { signOutChanges } from "../../server/sign-out";
import type { ActionResult } from "../../shell/action-result";
import { returnPath, signInAddress } from "../auth/auth-action";

export async function signOutAction(next?: unknown): Promise<never> {
  const store = await cookies();
  const session = Object.fromEntries(
    store.getAll().map(({ name, value }) => [name, value]),
  );
  // Next.js controls uncached POST action responses. Apply only cookies here, with cache headers for route handlers and the refresh proxy.
  const { cookies: changes } = await signOutChanges(session);
  for (const change of changes) store.set(change);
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
