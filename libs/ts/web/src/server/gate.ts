import "server-only";

import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import { cache } from "react";

import type { Surface } from "../api/discovery";
import { isReleased } from "../release";
import { routes, type RouteId } from "../routes";
import type { ConfirmationKind } from "./auth";
import { requestAddress } from "./address";
import { readDiscovery, readReleasedSurfaces } from "./discovery";
import { pageNamespace, type PageNamespace } from "./namespace";
import { getViewer, requireViewer, type Viewer } from "./session";

export type GateAnswer =
  | { kind: "open"; viewer: Viewer | null }
  | { kind: "notice"; address: string; viewer: Viewer };

/** Applies release, audience and navigation rules before the page reads its data. */
export const gate = cache((id: RouteId): Promise<GateAnswer> =>
  gateRoute(id, routes[id].surface),
);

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
    if (id === "inbox" && mode && !mode.entries.includes(id)) notFound();
  }
  return { kind: "open", viewer };
}
