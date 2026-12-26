import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";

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
import { formats } from "@lorebay/ui/format";

/** Whether the card may be drawn, so that only then its join prompt is read. */
function cardDue({ setup_card: card }: SpaceLayoutAnswer) {
  return Boolean(card && !card.hidden && !card.dismissed && !card.agent?.here);
}

/** What the Overview draws before any of its sources answers. */
export async function readOverview(
  { namespace, space, navigation }: Awaited<ReturnType<typeof readSpacePage>>,
  userId: string,
): Promise<OverviewClientProps> {
  const [layout, { frame }, timeZone, discovery, locale, t] = await Promise.all(
    [
      call(getSpaceLayout, { namespace: namespace.id, space: space.id }),
      readFrameProjection(),
      readFrameTimeZone(),
      readDiscovery(),
      getLocale(),
      getTranslations(),
    ],
  );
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
      ? await readInitialJoin(await requestAddress(), namespace.id, space.id)
      : undefined,
    setupCardLine: host.slots.setupCardLine?.(context),
    navigation: {
      namespace: namespace.slug,
      namespaceId: namespace.id,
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
      ? t("web.spaceOverview.header.archived")
      : space.held
        ? (space.hold?.sentence ?? t("web.spaceOverview.header.readOnly"))
        : undefined,
    today: formats(locale, timeZone).isoDay(asOf),
    asOf,
    spaceBanner: host.slots.spaceBanner?.(context),
  };
}
