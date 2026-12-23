import "server-only";

import { host } from "@host";
import { notFound } from "next/navigation";
import { cache } from "react";
import { getLocale } from "next-intl/server";

import type { Surface } from "../api/discovery";
import type { NavMode } from "../host";
import { isReleased } from "../capabilities";
import { pageRoute, type PageRouteEntry } from "../routes";
import { modeRedirect } from "../routes/page-navigation";
import type { ConfirmationKind } from "./auth";
import { requestAddress } from "./address";
import { WebApiError } from "./caller";
import { readDiscovery, readReleasedSurfaces } from "./discovery";
import { personalFrameMode } from "./frame-counts";
import { pageNamespace, type PageNamespace } from "./namespace";
import { getViewer, requireViewer, type Viewer } from "./session";
import { readPageRoutes, redirectWithPageQuery } from "./page-routes";

export type GateAnswer =
  | { kind: "open"; viewer: Viewer | null }
  | { kind: "notice"; address: string; viewer: Viewer };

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
  const viewer = await requireViewer(address);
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
  if (surface !== undefined && !(await readReleasedSurfaces()).has(surface)) {
    return { kind: "notice", address, viewer: await requireViewer(address) };
  }

  const publicAudience = audience === "any" || audience === "signed_out";
  const viewer = publicAudience
    ? await getViewer()
    : await requireViewer(address);
  if (audience === "signed_out" && viewer) notFound();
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
