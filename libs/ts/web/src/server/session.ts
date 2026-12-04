import "server-only";

import { host } from "@host";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { cache } from "react";

import { routePath } from "../routes";
import { webAddress } from "./address";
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
  const values: SessionCookies = Object.fromEntries(
    (await cookies()).getAll().map(({ name, value }) => [name, value]),
  );
  const state = await host.session.read(values);
  if (state.kind === "unreachable") throw new AccountStoreUnreachable();
  return state.kind === "signed_in" ? state : null;
});

/** Reads the viewer without refreshing or changing the browser's cookies. */
export const getViewer = cache(async (): Promise<Viewer | null> => {
  const session = await readSession();
  return session ? { userId: session.userId } : null;
});

/** Returns the viewer or sends the browser to sign in and return here. */
export async function requireViewer(path: string): Promise<Viewer> {
  const viewer = await getViewer();
  if (!viewer) redirectToSignIn(path);
  return viewer;
}

/** Reads the bearer for the session already checked on this request. */
export async function getAccessToken(): Promise<string | null> {
  return (await readSession())?.accessToken ?? null;
}

function redirectToSignIn(
  path: string,
  entry: "sign_in" | "second_step" = "sign_in",
): never {
  const address = webAddress(host.bases, routePath(entry));
  address.searchParams.set("next", path);
  redirect(address.href);
}

/** Redirects on an account or session refusal that changes the page's entry. */
export function endSessionOnRefusal(
  error: unknown,
  path: string,
): never | void {
  if (!(error instanceof WebApiError) || error.kind !== "problem") return;

  switch (error.code) {
    case "session.ended":
    case "caller.account_stopped":
    case "session.fresh_sign_in_required":
      redirectToSignIn(path);
    case "caller.account_deleted":
      redirect(webAddress(host.bases, routePath("account_deleted")).href);
    case "session.second_step_required":
      redirectToSignIn(path, "second_step");
  }
}
