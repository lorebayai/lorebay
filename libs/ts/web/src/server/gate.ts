import "server-only";

import { host } from "@host";
import { headers } from "next/headers";
import { notFound, redirect } from "next/navigation";
import { cache } from "react";
import { getLocale } from "next-intl/server";

import type { Surface } from "../api/discovery";
import { listNamespaces } from "../api/namespaces";
import type { Bases, NavMode } from "../host";
import { hasAppearanceSettings, isReleased } from "../capabilities";
import { isRouteId, pageRoute, type PageRouteEntry } from "../routes";
import { modeRedirect } from "../routes/page-navigation";
import type { ConfirmationKind } from "./auth";
import {
  accountDeletedHeader,
  requestAddress,
  returnAddress,
  signInEndedHeader,
} from "./address";
import { call, WebApiError } from "./caller";
import { configuredLocales } from "./configured-locales";
import { readDiscovery, readReleasedSurfaces } from "./discovery";
import { personalFrameMode } from "./frame-counts";
import { pageNamespace, type PageNamespace } from "./namespace";
import {
  acceptsSignIn,
  endedSignInAddress,
  getViewer,
  refusesSignIn,
  requireViewer,
  sayEnded,
  sessionRefusalAddress,
  type Viewer,
} from "./session";
import { readPageRoutes, redirectWithPageQuery } from "./page-routes";

export type GateAnswer =
  | { kind: "open"; viewer: Viewer | null }
  | { kind: "notice"; address: string; viewer: Viewer };

// Other shared public pages handle a refusal themselves, each with the page it has for it.
const checkedPages: ReadonlySet<string> = new Set([
  "sign_up",
  "setup_link",
  "auth_confirm",
  "second_step",
  "forgot_password",
  "sign_in_download",
]);

// One item is enough to learn whether the server takes the token, on any release of the web.
const readSignIn = cache(() => call(listNamespaces, { limit: 1 }));

/** The viewer, or null where the cookie holds no sign-in or one the server refuses. */
export const getAcceptedViewer = cache(async (): Promise<Viewer | null> => {
  const viewer = await getViewer();
  return viewer && (await acceptsSignIn(readSignIn)) ? viewer : null;
});

async function refusesCookieAs(code: string): Promise<boolean> {
  if (!(await getViewer())) return false;
  return readSignIn().then(
    () => false,
    (error: unknown) => error instanceof WebApiError && error.code === code,
  );
}

/** The viewer whose sign-in reads the server, which one still owing its second step does not. */
export async function getReadingViewer(): Promise<Viewer | null> {
  const viewer = await getViewer();
  if (!viewer) return null;
  return readSignIn().then(
    () => viewer,
    () => null,
  );
}

/** Whether the server refuses the cookie's sign-in because its account is deleted. */
export const isDeletedSignIn = async () =>
  (await headers()).has(accountDeletedHeader) ||
  (await refusesCookieAs("caller.account_deleted"));

const isEndedSignIn = async () =>
  (await headers()).has(signInEndedHeader) ||
  (await refusesCookieAs("session.ended"));

/** `signIn`, saying so where the server ended the browser's sign-in. */
export async function withEndedNotice(signIn: URL): Promise<URL> {
  return (await isEndedSignIn()) ? sayEnded(signIn) : signIn;
}

/**
 * Where the browser's sign-in ended, the sign-in address that says so and
 * returns to `path`. Requires the route to run behind `createProxy`.
 */
export async function endedSignIn(
  bases: Bases,
  path: string,
): Promise<URL | undefined> {
  return (await isEndedSignIn()) ? endedSignInAddress(bases, path) : undefined;
}

// Only a refusal redirects: an outage is left to the page's own reads and their failed states.
async function requireAcceptedViewer(address: string): Promise<Viewer> {
  const viewer = await requireViewer(address);
  await readSignIn().catch((error: unknown) => {
    if (!refusesSignIn(error)) return;
    const next = sessionRefusalAddress(host.bases, error, address);
    // Redirecting a page to itself would loop; it draws its notice instead.
    if (next && next.pathname !== returnAddress(host.bases, address).pathname)
      redirect(next.href);
  });
  return viewer;
}

/** Applies release, audience and navigation rules before the page reads its data. */
export const gate = cache(async (id: string): Promise<GateAnswer> => {
  const entry = pageRoute(id, readPageRoutes());
  if (!entry) notFound();
  if (id !== "inbox") return gateRoute(id, entry);
  const access = await readInboxAccess();
  if (access.kind === "denied") notFound();
  if (access.kind === "notice") return access;
  return { kind: "open", viewer: access.viewer };
});

export function inboxNavigation(mode: ReturnType<NavMode> | undefined) {
  const address = modeRedirect(mode, "inbox");
  if (address !== undefined) return { kind: "redirect", address } as const;
  return {
    kind: mode && !mode.entries.includes("inbox") ? "denied" : "open",
  } as const;
}

export function isInboxScopeDenial(error: unknown): boolean {
  return (
    error instanceof WebApiError &&
    error.kind === "problem" &&
    (error.status === 403 || error.status === 404)
  );
}

export const readInboxAccess = cache(async () => {
  const [address, released] = await Promise.all([
    requestAddress(),
    readReleasedSurfaces(),
  ]);
  const viewer = await requireAcceptedViewer(address);
  if (!isReleased("inbox", released))
    return { kind: "notice", address, viewer } as const;
  const namespace = await pageNamespace();
  const policy = inboxNavigation(
    personalFrameMode(await readDiscovery(), namespace, await getLocale()),
  );
  if (policy.kind === "redirect")
    redirectWithPageQuery(host.bases.web, policy.address, address);
  if (policy.kind === "denied") return { kind: "denied" } as const;
  return { kind: "open", viewer, namespace } as const;
});

const confirmationSurfaces: Record<ConfirmationKind, Surface> = {
  sign_up: "sign_in",
  sign_in: "sign_in",
  recovery: "recovery",
  email_change: "profile",
};

export function gateConfirmation(
  kind: ConfirmationKind | undefined,
): Promise<GateAnswer> {
  return gateRoute("auth_confirm", {
    ...readPageRoutes().auth_confirm,
    surface: kind ? confirmationSurfaces[kind] : "sign_in",
  });
}

async function gateRoute(
  id: string,
  { path, audience, frame, surface }: PageRouteEntry,
): Promise<GateAnswer> {
  const address = await requestAddress();
  if (audience === "signed_out") {
    const viewer = await (!isRouteId(id) || checkedPages.has(id)
      ? getAcceptedViewer()
      : getViewer());
    if (viewer) {
      const { searchParams } = new URL(address, host.bases.web);
      redirect(returnAddress(host.bases, searchParams.get("next")).href);
    }
  }
  const released =
    surface === undefined ? undefined : await readReleasedSurfaces();
  const available =
    id === "settings_appearance" && released
      ? hasAppearanceSettings(released, configuredLocales().length > 1)
      : surface === undefined || released?.has(surface);
  if (!available) {
    const viewer = await requireAcceptedViewer(address);
    return { kind: "notice", address, viewer };
  }

  const publicAudience = audience === "any" || audience === "signed_out";
  const checked = !isRouteId(id) || checkedPages.has(id);
  const viewer = publicAudience
    ? await (checked ? getAcceptedViewer() : getViewer())
    : await requireAcceptedViewer(address);
  let namespace: PageNamespace | undefined;
  if (audience === "space_lead" || typeof audience === "object") {
    namespace = await pageNamespace();
    const permission =
      audience === "space_lead" ? "read_content" : audience.permission;
    if (!namespace.permissions.has(permission)) notFound();
  }
  if (
    host.restrictedTo &&
    viewer &&
    frame === "shell" &&
    !path.startsWith("/[namespace]") &&
    !["request_link", "goal_link", "step_up_link"].includes(id)
  ) {
    const mode = host.restrictedTo({
      surfaces: await readReleasedSurfaces(),
      capabilities: (await readDiscovery()).capabilities,
      namespace: namespace ?? (await pageNamespace()),
      space: null,
      locale: await getLocale(),
    });
    const destination = modeRedirect(mode, id);
    if (destination !== undefined)
      redirectWithPageQuery(host.bases.web, destination, address);
  }
  return { kind: "open", viewer };
}
