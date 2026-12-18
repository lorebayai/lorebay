import "server-only";

import { host } from "@host";
import { redirect } from "next/navigation";

import { routePath, type RouteId } from "../../routes";
import { webAddress } from "../../server/address";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readFrameProjection } from "../../server/frame";
import { visibleModeEntries } from "../../server/frame-counts";
import { pageNamespace } from "../../server/namespace";
import { readSpace } from "../../server/space";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import type { RouteNavigation } from "../../shell/route-navigation";

/** Reads the namespace and space a page draws in, with the links its reader may open. */
export async function readSpacePage(scope: {
  namespace: string;
  space: string;
}) {
  const [namespace, space, { frame }, released, discovery] = await Promise.all([
    pageNamespace(),
    readSpace(scope.namespace, scope.space),
    readFrameProjection(),
    readReleasedSurfaces(),
    host.restrictedTo ? readDiscovery() : undefined,
  ]);
  const spaceEntries =
    discovery &&
    visibleModeEntries(
      host.restrictedTo?.({
        namespace,
        capabilities: discovery.capabilities,
        surfaces: released,
        space: { id: space.id, slug: space.slug },
      }),
    );
  const navigation: RouteNavigation = {
    released,
    namespace: namespace.slug,
    permissions: namespace.permissions,
    restrictedTo:
      spaceEntries?.filter((id) => frame.restrictedTo?.includes(id) ?? true) ??
      frame.restrictedTo,
    spaces: [
      {
        id: space.id,
        href: routePath("space", {
          namespace: namespace.slug,
          space: space.slug,
        }),
        lead: space.role === "owner" || space.role === "admin",
      },
    ],
  };
  return { namespace, space, navigation };
}

/** Sends an address with the space's old slug to its current one, keeping the query. */
export function redirectToCurrentSpace(
  address: string,
  route: RouteId,
  params: Readonly<Record<string, string>> & { space: string },
  slug: string,
) {
  if (slug === params.space) return;
  const target = webAddress(
    host.bases,
    routePath(route, { ...params, space: slug }),
  );
  target.search = new URL(address, host.bases.web).search;
  redirect(target.href);
}

export function SpacePageFailure({
  address,
  detail,
}: {
  address: string;
  detail?: string;
}) {
  const base = new URL(host.bases.web);
  const { pathname, search } = new URL(address, base);
  return (
    <AddressStateView
      state="error"
      detail={
        detail && !/^Lorebay couldn['’]t/i.test(detail) ? detail : undefined
      }
      retryHref={new URL(pathname + search, base.origin).href}
    />
  );
}
