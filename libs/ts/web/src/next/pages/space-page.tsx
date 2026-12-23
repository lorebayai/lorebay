import "server-only";

import { host } from "@host";
import { getLocale } from "next-intl/server";

import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import {
  readPageRoutes,
  redirectWithPageQuery,
} from "../../server/page-routes";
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
  const locale = await getLocale();
  const spaceEntries =
    discovery &&
    visibleModeEntries(
      host.restrictedTo?.({
        namespace,
        capabilities: discovery.capabilities,
        surfaces: released,
        space: { id: space.id, slug: space.slug },
        locale,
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

type SpaceAddress = { id: string; slug: string };

export function noteMovedSpace(
  target: URL,
  requested: string,
  space: SpaceAddress,
) {
  if (requested !== space.slug && requested.toLowerCase() !== space.id)
    target.searchParams.set("notice", "moved");
}
export function redirectToCurrentSpace(
  address: string,
  route: string,
  params: Readonly<Record<string, string>> & { space: string },
  space: SpaceAddress,
) {
  if (space.slug === params.space) return;
  const target = webAddress(
    host.bases,
    routePath(route, { ...params, space: space.slug }, readPageRoutes()),
  );
  noteMovedSpace(target, params.space, space);
  redirectWithPageQuery(host.bases.web, target.href, address);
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
