import { host } from "@host";
import type { Metadata } from "next";
import { Notice } from "@lorebay/ui/notice";
import { getLocale, getTranslations } from "next-intl/server";

export async function generateMetadata(): Promise<Metadata> {
  const t = await getTranslations();
  return { title: t("web.shell.pageNames.feed") };
}

import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import {
  readAllSpaces,
  readFrameProjection,
  readFrameTimeZone,
} from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { FeedClient } from "./feed-client";
import { feedQuery, readFeed } from "./feed-data";
import LinkNoticePage from "./link-notice";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

type Params = { namespace?: string; space?: string };

async function readFeedLocation(route: Params, address: string) {
  if (route.namespace && route.space) {
    const { namespace, space, navigation } = await readSpacePage({
      namespace: route.namespace,
      space: route.space,
    });
    redirectToCurrentSpace(
      address,
      "space_feed",
      { namespace: namespace.slug, space: route.space },
      space,
    );
    return { namespace, space, navigation };
  }
  const [namespace, { frame }] = await Promise.all([
    pageNamespace(),
    readFrameProjection(),
  ]);
  return {
    namespace,
    space: undefined,
    navigation: {
      namespace: namespace.slug,
      permissions: namespace.permissions,
      spaces: frame.spaces,
      released: frame.released,
      restrictedTo: frame.restrictedTo,
    },
  };
}

async function FeedPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<Search>;
}) {
  const [address, route] = await Promise.all([requestAddress(), params]);
  const result = await guardedRead(address, async () => {
    const admission = await gate(route.space ? "space_feed" : "feed");
    if (admission.kind === "notice" || !admission.viewer) return null;
    const { namespace, space, navigation } = await readFeedLocation(
      route,
      address,
    );
    const filters = feedQuery(await searchParams, space?.slug);
    if (!filters) return { invalid: true } as const;
    const scope = { namespace: namespace.slug, ...filters };
    const seen = isReleased("seen_state", navigation.released);
    const [data, timeZone, spaces, archived, discovery] = await Promise.all([
      readFeed(scope, seen, Boolean(space)),
      readFrameTimeZone(),
      space ? [] : readAllSpaces(namespace.slug),
      space ? [] : readAllSpaces(namespace.slug, "archived"),
      space && host.slots.spaceBanner ? readDiscovery() : undefined,
    ]);
    return {
      namespace,
      space,
      navigation,
      scope,
      data,
      timeZone,
      spaces: [
        ...spaces.map((item) => ({ ...item, archived: false })),
        ...archived.map((item) => ({ ...item, archived: true })),
      ],
      discovery,
      seen,
      viewerId: admission.viewer.userId,
    };
  });

  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (!result.value) return <LinkNoticePage />;
  const t = await getTranslations();
  if ("invalid" in result.value) {
    const retry = new URL(address, host.bases.web);
    for (const filter of ["agent", "person", "space", "kind", "goal"])
      retry.searchParams.delete(filter);
    return (
      <SpacePageFailure
        address={retry.href}
        detail={t("web.catchUp.feed.invalidFilters")}
      />
    );
  }
  const {
    namespace,
    space,
    navigation,
    scope,
    data,
    timeZone,
    spaces,
    discovery,
    seen,
    viewerId,
  } = result.value;
  const locale = await getLocale();
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <FeedClient
        key={JSON.stringify([namespace.id, space?.id, scope, seen])}
        data={data}
        scope={scope}
        spaces={spaces}
        space={space && { ...space, archived: space.state === "archived" }}
        navigation={navigation}
        webBase={host.bases.web}
        timeZone={timeZone}
        viewerId={viewerId}
        spaceBanner={
          space && (
            <>
              {discovery &&
                host.slots.spaceBanner?.(
                  slotContext(discovery, namespace, space, locale),
                )}
              {space.state === "archived" ? (
                <Notice>{t("web.catchUp.feed.spaceArchived")}</Notice>
              ) : space.held ? (
                <Notice tone="warning">
                  {t("web.catchUp.feed.spaceReadOnly")}
                </Notice>
              ) : null}
            </>
          )
        }
      />
    </>
  );
}

export default withAreas(
  ["agents", "catchUp", "files", "requests", "spaces"],
  FeedPage,
);
