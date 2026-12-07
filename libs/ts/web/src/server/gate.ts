import "server-only";

import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import { cache } from "react";

import type { Surface } from "../api/discovery";
import type { NavMode } from "../host";
import { isReleased } from "../capabilities";
import { routes, type RouteId } from "../routes";
import type { ConfirmationKind } from "./auth";
import { requestAddress } from "./address";
import { WebApiError } from "./caller";
import { readDiscovery, readReleasedSurfaces } from "./discovery";
import { personalFrameMode } from "./frame-counts";
import { pageNamespace, type PageNamespace } from "./namespace";
import { getViewer, requireViewer, type Viewer } from "./session";

export type GateAnswer =
  | { kind: "open"; viewer: Viewer | null }
  | { kind: "notice"; address: string; viewer: Viewer };

/** Applies release, audience and navigation rules before the page reads its data. */
export const gate = cache(async (id: RouteId): Promise<GateAnswer> => {
  if (id !== "inbox") return gateRoute(id, routes[id].surface);
  const access = await readInboxAccess();
  if (access.kind === "denied") notFound();
  if (access.kind === "notice") return access;
  return { kind: "open", viewer: access.viewer };
});

export function inboxNavigation(mode: ReturnType<NavMode> | undefined) {
  const address = mode?.redirects.inbox;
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
    personalFrameMode(await readDiscovery(), namespace),
  );
  if (policy.kind === "redirect") redirect(policy.address);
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
  return gateRoute(
    "auth_confirm",
    kind ? confirmationSurfaces[kind] : "sign_in",
  );
}

async function gateRoute(id: RouteId, surface: Surface): Promise<GateAnswer> {
  const { path, audience, frame } = routes[id];
  const [address, released] = await Promise.all([
    requestAddress(),
    readReleasedSurfaces(),
  ]);
  if (!isReleased(surface, released)) {
    return { kind: "notice", address, viewer: await requireViewer(address) };
  }

  if (audience === "any" || audience === "signed_out") {
    const viewer = await getViewer();
    if (audience === "signed_out" && viewer) notFound();
    return { kind: "open", viewer };
  }

  const viewer = await requireViewer(address);
  let namespace: PageNamespace | undefined;
  if (audience !== "signed_in") {
    namespace = await pageNamespace();
    const permission =
      audience === "space_lead" ? "read_content" : audience.permission;
    if (!namespace.permissions.has(permission)) notFound();
  }
  if (
    host.restrictedTo &&
    frame === "shell" &&
    !path.startsWith("/[namespace]") &&
    !path.endsWith("/[token]")
  ) {
    const mode = host.restrictedTo({
      surfaces: released,
      capabilities: (await readDiscovery()).capabilities,
      namespace: namespace ?? (await pageNamespace()),
      space: null,
    });
    const destination = mode?.redirects[id];
    if (destination !== undefined) redirect(destination);
  }
  return { kind: "open", viewer };
}
