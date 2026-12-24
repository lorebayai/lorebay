import { host } from "@host";
import { getLocale } from "next-intl/server";

import { getSpaceLayout } from "../../api/layouts";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { readFrameProjection, readFrameTimeZone } from "../../server/frame";
import { slotContext } from "../../slots";
import type { OverviewClientProps } from "./overview-client";
import type { readSpacePage } from "./space-page";
import { calendarDayInZone } from "./files-data";

/** What the Overview draws before any of its sources answers. */
export async function readOverview(
  { namespace, space, navigation }: Awaited<ReturnType<typeof readSpacePage>>,
  userId: string,
): Promise<OverviewClientProps> {
  const [layout, { frame }, timeZone, discovery, locale] = await Promise.all([
    call(getSpaceLayout, { namespace: namespace.slug, space: space.id }),
    readFrameProjection(),
    readFrameTimeZone(),
    readDiscovery(),
    getLocale(),
  ]);
  const archived = space.state === "archived";
  const asOf = Date.now();
  return {
    namespaceId: namespace.id,
    navigation: {
      namespace: namespace.slug,
      released: [...navigation.released],
      permissions: [...namespace.permissions],
      restrictedTo: navigation.restrictedTo,
      spaces: navigation.spaces,
    },
    webBase: host.bases.web,
    space: {
      id: space.id,
      slug: space.slug,
      name: space.name,
      // Nothing in an archived or held space takes a change.
      role: archived || space.held ? "viewer" : space.role,
      counts: space.counts,
    },
    viewer: {
      id: namespace.person_id ?? userId,
      name: frame.viewer.name,
    },
    layout,
    headline: archived
      ? "This space is archived."
      : space.held
        ? (space.hold?.sentence ?? "This space is read-only.")
        : undefined,
    today: calendarDayInZone(new Date(asOf).toISOString(), timeZone),
    asOf,
    spaceBanner: host.slots.spaceBanner?.(
      slotContext(discovery, namespace, space, locale),
    ),
  };
}
