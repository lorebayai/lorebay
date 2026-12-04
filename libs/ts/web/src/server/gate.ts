import "server-only";

import { notFound } from "next/navigation";

import { releasedSurfaces } from "../api/discovery";
import { isReleased } from "../release";
import { routes, type RouteId } from "../routes";
import { requestAddress } from "./address";
import { readDiscovery } from "./discovery";
import { pageNamespace } from "./namespace";
import { getViewer, requireViewer, type Viewer } from "./session";

export type GateAnswer =
  | { kind: "open"; viewer: Viewer | null }
  | { kind: "notice"; address: string; viewer: Viewer };

/** Applies the page's release and audience rules before it reads its data. */
export async function gate(id: RouteId): Promise<GateAnswer> {
  const { surface, audience } = routes[id];
  const [address, discovery] = await Promise.all([
    requestAddress(),
    readDiscovery(),
  ]);
  if (!isReleased(surface, releasedSurfaces(discovery))) {
    return { kind: "notice", address, viewer: await requireViewer(address) };
  }

  if (audience === "any" || audience === "signed_out") {
    const viewer = await getViewer();
    if (audience === "signed_out" && viewer) notFound();
    return { kind: "open", viewer };
  }

  const viewer = await requireViewer(address);
  if (audience !== "signed_in") {
    const { permissions } = await pageNamespace();
    const permission =
      audience === "space_lead" ? "read_content" : audience.permission;
    if (!permissions.has(permission)) notFound();
  }
  return { kind: "open", viewer };
}
