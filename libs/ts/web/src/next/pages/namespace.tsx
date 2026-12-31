import { formats } from "@lorebay/ui/format";
import { host } from "@host";
import { notFound, unstable_rethrow } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";
import { Suspense } from "react";
import { pageTitleMetadata } from "../page-metadata";

import { listGoalsPage } from "../../api/goals";
import { getNamespacePersonRequest } from "../../api/requests";
import { isMemberSpace, type ListedSpace } from "../../api/spaces";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { redirectWithPageQuery } from "../../server/page-routes";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import {
  readAllSpaces,
  readSpaceDirectory,
  readFrameProjection,
  readFrameTimeZone,
} from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { readNamespaceNavigation } from "../../server/namespace-navigation";
import { endSessionOnRefusal } from "../../server/session";
import { routeIsVisible, viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { Messages } from "../messages";
import { FocusedRequestClient } from "./focused-request-client";
import LinkNoticePage from "./link-notice";
import { inboxAddress } from "./notice-namespace";
import { readInbox } from "./inbox-data";
import {
  requestRowActivity,
  requestView,
  resolutionOutcome,
  updateActivity,
} from "./inbox-projection";
import { NamespaceClient, NamespaceLoading } from "./namespace-client";
import { PersonalNamespaceUpdatesClient } from "./personal-namespace-client";
import { PersonalUpdatesLoading } from "../../views/catch-up/catch-up/personal-namespace/personal-namespace-updates-view";
import { goalHealthForDirectory, walkGoalsPage } from "./goals-data";
import {
  directorySpace,
  namespaceQuery,
  type NamespaceQuery,
} from "./namespace-projection";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";
import {
  isSupportedFocusedRequest,
  projectFocusedRequest,
  type FocusedRequestModel,
} from "./request-projection";
import { SpacePageFailure } from "./space-page";

export const generateMetadata = pageTitleMetadata("spaces");

async function readSpacesGoalHealth(
  namespaceId: string,
  spaces: readonly ListedSpace[],
  address: string,
) {
  const joined = spaces.filter(isMemberSpace);
  const healthBySpace = new Map<
    string,
    ReturnType<typeof goalHealthForDirectory>
  >();
  const batchSize = getConfig().lists.spacesAtOnce;
  for (let start = 0; start < joined.length; start += batchSize) {
    const batch = joined.slice(start, start + batchSize);
    await Promise.all(
      batch.map(async (space) => {
        try {
          const { items } = await walkGoalsPage((cursor) =>
            call(listGoalsPage, {
              namespace: namespaceId,
              space: space.id,
              limit: 100,
              cursor,
            }),
          );
          healthBySpace.set(space.id, goalHealthForDirectory(items));
        } catch (error) {
          unstable_rethrow(error);
          endSessionOnRefusal(error, address);
        }
      }),
    );
  }
  return healthBySpace;
}

async function Spaces({
  namespaceId,
  address,
  query,
  focusedRequest,
}: {
  namespaceId: string;
  address: string;
  query: NamespaceQuery;
  focusedRequest?: FocusedRequestModel;
}) {
  const result = await guardedRead(address, async () => {
    const readAt = new Date();
    const [
      listed,
      archived,
      { frame },
      { namespace, navigation },
      discovery,
      locale,
      timeZone,
    ] = await Promise.all([
      readSpaceDirectory(namespaceId),
      readAllSpaces(namespaceId, "archived"),
      readFrameProjection(),
      readNamespaceNavigation(),
      readDiscovery(),
      getLocale(),
      readFrameTimeZone(),
    ]);
    const healthBySpace = routeIsVisible(navigation, "goals")
      ? await readSpacesGoalHealth(namespaceId, listed, address)
      : new Map<string, ReturnType<typeof goalHealthForDirectory>>();
    return {
      listed,
      archived,
      healthBySpace,
      format: formats(locale, timeZone),
      readAt,
      waiting: frame.counts.spaces,
      namespace,
      navigation,
      discovery,
    };
  });
  if (result.kind === "failed") {
    const t = await getTranslations();
    return (
      <SpacePageFailure
        address={address}
        detail={result.detail ?? t("web.spaces.namespace.loadError")}
      />
    );
  }
  const {
    listed,
    archived,
    healthBySpace,
    format,
    readAt,
    waiting,
    namespace,
    navigation,
    discovery,
  } = result.value;
  const personal = namespace.kind === "personal";
  const href = (space: { slug: string }) =>
    webAddress(
      host.bases,
      routePath("space", { namespace: namespace.slug, space: space.slug }),
    ).href;
  const archivedSpaces = archived.map((space) => ({
    ...directorySpace(space, 0, href(space)),
    archived: {
      at: space.archived_at ?? undefined,
      by: space.archived_by ?? undefined,
      date: space.archived_at
        ? format.date(space.archived_at, readAt)
        : undefined,
    },
  }));
  const spaces = [
    ...listed.map((space) =>
      directorySpace(
        space,
        waiting[space.id] ?? 0,
        href(space),
        healthBySpace.get(space.id),
      ),
    ),
    ...archivedSpaces,
  ];
  const restorableIds = isReleased("space_settings", navigation.released)
    ? archived
        .filter((space) => space.role === "owner" && !space.held)
        .map((space) => space.id)
    : [];
  return (
    <NamespaceClient
      key={viewStateKey(namespace.id)}
      organization={namespace.name}
      namespace={namespace.slug}
      namespaceId={namespace.id}
      navigation={navigation}
      webBase={host.bases.web}
      spaces={spaces}
      restorableIds={restorableIds}
      query={query}
      focusedRequest={focusedRequest}
      personal={personal}
      spacesTabEmpty={
        personal && spaces.length === 0
          ? host.slots.spacesTabEmpty?.(
              slotContext(discovery, namespace, null, await getLocale()),
            )
          : undefined
      }
      privateSpaceReach={
        personal
          ? undefined
          : host.slots.privateSpaceReach?.(
              slotContext(discovery, namespace, null, await getLocale()),
            )
      }
    />
  );
}

async function PersonalUpdates({
  namespace,
  viewerId,
  address,
}: {
  namespace: Awaited<ReturnType<typeof pageNamespace>>;
  viewerId: string;
  address: string;
}) {
  const result = await guardedRead(address, async () => {
    const [data, { frame }, { navigation }, timeZone, t, locale] =
      await Promise.all([
        readInbox(namespace.slug, namespace.id, {
          tab: "all",
          order: "default",
        }),
        readFrameProjection(),
        readNamespaceNavigation(),
        readFrameTimeZone(),
        getTranslations(),
        getLocale(),
      ]);
    const scope = {
      namespace: namespace.slug,
      namespaceId: namespace.id,
      viewer: viewerId,
    };
    const rows = data.items.map((item) =>
      "row" in item
        ? requestRowActivity(
            item.row,
            requestView(
              t,
              locale,
              item.row,
              scope,
              data.readAt,
              undefined,
              undefined,
              timeZone,
            ),
            data.readAt,
            false,
            resolutionOutcome(t, item.row, namespace.person_id),
            t,
            namespace.person_id,
          )
        : updateActivity(
            item.update,
            data.readAt,
            host.bases.web,
            undefined,
            t,
            namespace.person_id,
          ),
    );
    return {
      rows,
      unreadIds: rows.filter((row) => row.unread).map((row) => row.id),
      hasMore: Boolean(data.cursor),
      readAt: data.readAt,
      timeZone,
      locale,
      navigation,
      orgActor: {
        name: frame.namespace.name,
        initial: frame.namespace.initial,
        type: "org" as const,
        logo: frame.namespace.logo,
      },
    };
  });
  if (result.kind === "failed") {
    const t = await getTranslations();
    return (
      <SpacePageFailure
        address={address}
        detail={result.detail ?? t("web.spaces.personalUpdates.errorDetail")}
      />
    );
  }
  const {
    rows,
    unreadIds,
    hasMore,
    readAt,
    timeZone,
    locale,
    navigation,
    orgActor,
  } = result.value;
  const inboxAll = inboxAddress(namespace.slug);
  inboxAll.searchParams.set("view", "all");
  return (
    <PersonalNamespaceUpdatesClient
      key={viewStateKey(namespace.id)}
      title={namespace.name}
      rows={rows}
      unreadIds={unreadIds}
      orgActor={orgActor}
      readAt={readAt}
      timeZone={timeZone}
      locale={locale}
      navigation={navigation}
      webBase={host.bases.web}
      hasMore={hasMore}
      inboxHref={inboxAll.href}
    />
  );
}

async function readNamespacePage(requestQuery: string | undefined) {
  const [access, released] = await Promise.all([
    gate("namespace"),
    readReleasedSurfaces(),
  ]);
  // A request without a space has this page alone, with or without the focused view.
  const requestRef = requestQuery || undefined;
  if (access.kind === "notice" && !requestRef)
    return { kind: "notice" } as const;
  const namespace = await pageNamespace();
  const personalOff =
    namespace.kind === "personal" && !isReleased("personal_spaces", released);
  if (personalOff && !requestRef) {
    if (!isReleased("inbox", released)) return { kind: "notice" } as const;
    if (!access.viewer || !namespace.person_id) notFound();
    return {
      kind: "personal_updates",
      namespace,
      viewerId: access.viewer.userId,
    } as const;
  }
  let focusedRequest: FocusedRequestModel | undefined;
  if (requestRef) {
    if (
      !getNamespacePersonRequest.input.shape.request.safeParse(requestRef)
        .success
    ) {
      notFound();
    }
    const [timeZone, focusedRaw] = await Promise.all([
      readFrameTimeZone(),
      call(getNamespacePersonRequest, {
        namespace: namespace.slug,
        request: requestRef,
      }).catch((error: unknown) => {
        if (
          error instanceof WebApiError &&
          error.kind === "problem" &&
          (error.code === "not_found.generic" ||
            error.status === 404 ||
            error.status === 403)
        ) {
          return null;
        }
        throw error;
      }),
    ]);
    if (!focusedRaw) notFound();
    if (focusedRaw.space !== null) {
      return {
        kind: "redirect",
        href: webAddress(
          host.bases,
          routePath("request", {
            namespace: namespace.slug,
            space: focusedRaw.space.slug,
            key: focusedRaw.key ?? focusedRaw.id,
          }),
        ).href,
      } as const;
    }
    if (!isSupportedFocusedRequest(focusedRaw)) {
      if (namespace.kind === "personal" || access.kind === "notice") {
        return { kind: "notice" } as const;
      }
      notFound();
    }
    const [t, locale] = await Promise.all([getTranslations(), getLocale()]);
    focusedRequest = projectFocusedRequest(t, focusedRaw, {
      webBase: host.bases.web,
      locale,
      now: Date.now(),
      timeZone,
      namespace: namespace.slug,
      namespaceId: namespace.id,
      reader: namespace.person_id,
    });
  }
  return {
    kind: "open",
    namespace,
    focusedRequest,
    requestOnly: personalOff || access.kind === "notice",
    released,
  } as const;
}

async function NamespacePage({
  searchParams,
}: {
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const query = namespaceQuery(await searchParams);
  const result = await guardedRead(address, () =>
    readNamespacePage(query.request),
  );
  if (result.kind === "failed") {
    const t = await getTranslations();
    return (
      <SpacePageFailure
        address={address}
        detail={result.detail ?? t("web.spaces.namespace.loadError")}
      />
    );
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "redirect")
    redirectWithPageQuery(host.bases.web, result.value.href, address, [
      "request",
    ]);
  if (result.value.kind === "personal_updates") {
    const { namespace, viewerId } = result.value;
    return (
      <>
        <DrawnNamespace id={namespace.id} address={address} />
        <Messages areas={["web.catchUp", "ui.files", "ui.goals", "requests"]}>
          <Suspense fallback={<PersonalUpdatesLoading />}>
            <PersonalUpdates
              namespace={namespace}
              viewerId={viewerId}
              address={address}
            />
          </Suspense>
        </Messages>
      </>
    );
  }
  const { namespace, focusedRequest, requestOnly, released } = result.value;
  if (requestOnly) {
    return (
      <>
        <DrawnNamespace id={namespace.id} address={address} />
        <Messages
          areas={[
            "ui.diffView",
            "ui.files",
            "ui.goals",
            "web.knowledge",
            "web.focusedRequest",
            "web.requestReview",
            "requests",
          ]}
        >
          <FocusedRequestClient
            variant="page"
            model={focusedRequest}
            navigation={{
              released,
              namespace: namespace.slug,
              permissions: namespace.permissions,
            }}
          />
        </Messages>
      </>
    );
  }
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <Messages
        areas={[
          "ui.diffView",
          "ui.files",
          "ui.goals",
          "web.home",
          "web.knowledge",
          "web.focusedRequest",
          "web.requestReview",
          "requests",
          "ui.spaces",
          "web.spaceManage",
        ]}
      >
        <Suspense fallback={<NamespaceLoading />}>
          <Spaces
            namespaceId={namespace.id}
            address={address}
            query={query}
            focusedRequest={focusedRequest}
          />
        </Suspense>
      </Messages>
    </>
  );
}

export default NamespacePage;
