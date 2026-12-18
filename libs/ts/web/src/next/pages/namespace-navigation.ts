import "server-only";

import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameProjection } from "../../server/frame";
import { pageNamespace, type PageNamespace } from "../../server/namespace";
import type { RouteNavigation } from "../../shell/route-navigation";

export async function readNamespaceNavigation(): Promise<{
  namespace: PageNamespace;
  navigation: RouteNavigation;
}> {
  const [namespace, { frame }, released] = await Promise.all([
    pageNamespace(),
    readFrameProjection(),
    readReleasedSurfaces(),
  ]);
  return {
    namespace,
    navigation: {
      released,
      namespace: namespace.slug,
      permissions: namespace.permissions,
      restrictedTo: frame.restrictedTo,
      spaces: frame.spaces.map(({ id, href, lead }) => ({ id, href, lead })),
    },
  };
}
