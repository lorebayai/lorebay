import "server-only";

import { host } from "@host";
import { cookies, headers } from "next/headers";
import { redirect } from "next/navigation";
import { cache } from "react";

import { routePath } from "../routes";
import type { Bases } from "../host";
import { accountDeletedHeader, signInEndedHeader, webAddress } from "./address";
import { WebApiError } from "./caller";
import type { SessionCookies } from "./session-cookie";

export type Viewer = { userId: string };

export class AccountStoreUnreachable extends Error {
  constructor() {
    super("The account store did not answer.");
    this.name = "AccountStoreUnreachable";
  }
}

const readSession = cache(async () => {
  // A cookie expired earlier in the request stays in the store with an empty value.
  const values: SessionCookies = Object.fromEntries(
    (await cookies())
      .getAll()
      .filter(({ value }) => value !== "")
      .map(({ name, value }) => [name, value]),
  );
  const state = await host.session.read(values);
  if (state.kind === "unreachable") throw new AccountStoreUnreachable();
  if (state.kind !== "signed_in") return null;
  // The proxy renews a token before it expires, so an expired one means the store didn't answer.
  if (state.expiresAt.getTime() <= Date.now())
    throw new AccountStoreUnreachable();
  return state;
});

/** Reads the viewer without refreshing or changing the browser's cookies. */
export const getViewer = cache(async (): Promise<Viewer | null> => {
  const session = await readSession();
  return session ? { userId: session.userId } : null;
});

/** Returns the viewer or sends the browser to sign in and return here. */
export async function requireViewer(path: string): Promise<Viewer> {
  const viewer = await getViewer();
  if (viewer) return viewer;
  const incoming = await headers();
  if (incoming.has(accountDeletedHeader)) {
    redirect(webAddress(host.bases, routePath("account_deleted")).href);
  }
  const address = incoming.has(signInEndedHeader)
    ? endedSignInAddress(host.bases, path)
    : signInAddress(host.bases, path, "sign_in");
  redirect(address.href);
}

/** Reads the bearer for the session already checked on this request. */
export async function getAccessToken(): Promise<string | null> {
  return (await readSession())?.accessToken ?? null;
}

export function signInAddress(
  bases: Bases,
  path: string,
  entry: "sign_in" | "second_step" = "sign_in",
) {
  const address = webAddress(bases, routePath(entry));
  address.searchParams.set("next", path);
  return address;
}

/** Adds to a sign-in address that the browser's sign-in ended. */
export function sayEnded(signIn: URL) {
  signIn.searchParams.set("notice", "session.ended");
  return signIn;
}

/** The sign-in page, saying why the browser is there. */
export function endedSignInAddress(bases: Bases, path: string) {
  return sayEnded(signInAddress(bases, path, "sign_in"));
}

/** Carries the save's outcome across a refused sign-in. */
export function passwordRefusalAddress(
  bases: Bases,
  path: string,
  unconfirmed: boolean,
) {
  const signIn = endedSignInAddress(bases, path);
  signIn.searchParams.set(
    "notice",
    unconfirmed ? "password.save_unconfirmed" : "password.not_saved",
  );
  return signIn;
}

/** Whether the server's answer refuses the sign-in itself, not only what was asked. */
export function refusesSignIn(error: unknown): boolean {
  return (
    error instanceof WebApiError &&
    error.kind === "problem" &&
    (error.status === 401 || error.code === "caller.account_stopped")
  );
}

/** Whether the server accepts the sign-in that `read` sends; throws where it can't say. */
export async function acceptsSignIn(
  read: () => Promise<unknown>,
): Promise<boolean> {
  try {
    await read();
    return true;
  } catch (error) {
    if (refusesSignIn(error)) return false;
    // A pending second step or a Host's rule refuses the read, not the sign-in.
    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      (error.status === 402 || error.status === 403)
    )
      return true;
    throw error;
  }
}

/** Redirects on an account or session refusal that changes the page's entry. */
export function endSessionOnRefusal(
  error: unknown,
  path: string,
): never | void {
  const address = sessionRefusalAddress(host.bases, error, path);
  if (address) redirect(address.href);
}

export function sessionRefusalAddress(
  bases: Bases,
  error: unknown,
  path: string,
): URL | undefined {
  if (!(error instanceof WebApiError) || error.kind !== "problem") return;

  switch (error.code) {
    case "session.ended":
      return endedSignInAddress(bases, path);
    // The server holds no account or session for the token, as after a restore from backup.
    case "auth.unauthorized":
    case "caller.account_stopped":
      return signInAddress(bases, path, "sign_in");
    case "session.fresh_sign_in_required": {
      const address = signInAddress(bases, path, "sign_in");
      address.searchParams.set("fresh", "1");
      // The return address may be only the page that started the export.
      if (error.operation?.startsWith("/v1/namespaces/{namespace}/exports"))
        address.searchParams.set("for", "export");
      return address;
    }
    case "caller.account_deleted":
      return webAddress(bases, routePath("account_deleted"));
    case "session.second_step_required":
      return signInAddress(bases, path, "second_step");
  }
}
