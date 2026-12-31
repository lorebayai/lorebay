import { writesClosed } from "../../api/space-settings";
import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";

import { getHomeLayout } from "../../api/home";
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
  const closed = writesClosed(space);
  const [layout, { frame }, timeZone, discovery, locale, t, home] =
    await Promise.all([
      call(getSpaceLayout, { namespace: namespace.id, space: space.id }),
      readFrameProjection(),
      readFrameTimeZone(),
      readDiscovery(),
      getLocale(),
      getTranslations(),
      !closed && navigation.released.has("home")
        ? call(getHomeLayout, { namespace: namespace.id }).catch(
            () => undefined,
          )
        : Promise.resolve(undefined),
    ]);
  const initialAddedToHome = home?.layout
    ? home.layout.widgets
        .filter((widget) => widget.from_space === space.id)
        .map((widget) => widget.kind)
    : undefined;
  const asOf = Date.now();
  const due = !closed && cardDue(layout);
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
      role: space.role,
      counts: space.counts,
    },
    viewer: {
      id: namespace.person_id ?? userId,
      name: frame.viewer.name,
    },
    layout,
    initialAddedToHome,
    readOnly: Boolean(closed),
    headline:
      closed === "held"
        ? (space.hold?.sentence ?? t("web.pageServer.overview.readOnly"))
        : undefined,
    today: formats(locale, timeZone).isoDay(asOf),
    spaceBanner: host.slots.spaceBanner?.(context),
  };
}
