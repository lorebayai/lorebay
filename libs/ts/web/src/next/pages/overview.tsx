import { host } from "@host";
import { getLocale } from "next-intl/server";

import { getSpaceLayout, type SpaceLayoutAnswer } from "../../api/layouts";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readDiscovery } from "../../server/discovery";
import { readFrameProjection, readFrameTimeZone } from "../../server/frame";
import { readInitialJoin } from "../../server/join-prompt";
import { slotContext } from "../../slots";
import type { OverviewClientProps } from "./overview-client";
import type { readSpacePage } from "./space-page";
import { calendarDayInZone } from "./files-data";

/** Whether the card may be drawn, so that only then its join prompt is read. */
function cardDue({ setup_card: card }: SpaceLayoutAnswer) {
  return Boolean(card && !card.hidden && !card.dismissed && !card.agent?.here);
}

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
  const due = cardDue(layout);
  const context = slotContext(discovery, namespace, space, locale);
  return {
    namespaceId: namespace.id,
    namespaceName: namespace.name,
    personalNamespace: namespace.kind === "personal",
    connectCheck: getConfig().connect,
    initialJoin: due
      ? await readInitialJoin(await requestAddress(), namespace.slug, space.id)
      : undefined,
    setupCardLine: due ? host.slots.setupCardLine?.(context) : undefined,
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
    spaceBanner: host.slots.spaceBanner?.(context),
  };
}
