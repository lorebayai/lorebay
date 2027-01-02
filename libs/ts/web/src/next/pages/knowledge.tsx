import { getLocale, getTranslations } from "next-intl/server";
import { host } from "@host";
import { notFound } from "next/navigation";
import { pageTitleMetadata } from "../page-metadata";

import { formats } from "@lorebay/ui/format";
import { listAgents } from "../../api/agents";
import { getKnowledgeRequest } from "../../api/knowledge";
import { emailOffered, isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { decodeSegment } from "../../routes/web-address";
import { requestAddress, webAddress } from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import {
  readPageRoutes,
  redirectWithPageQuery,
} from "../../server/page-routes";
import { call, WebApiError } from "../../server/caller";
import { readFrameProjection, readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import {
  parseVersionQuery,
  resolveKnowledgeAddress,
} from "../../server/knowledge";
import { readKnowledgeHealthSummary } from "../../server/knowledge-health";
import {
  readKnowledgeReviewData,
  readWayToChange,
} from "../../server/knowledge-review";
import { requireViewer } from "../../server/session";
import { readRecordPin } from "../../server/record-pin-read";
import { PinUndoScope } from "../../shell/pin-undo";
import { viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import type { PersonalContextAccess } from "../../views/spaces/knowledge/personal-context/personal-context-model";
import { DrawnNamespace } from "../layouts/current-namespace";
import { MovedAddress } from "../layouts/moved-address";
import { withAreas } from "../messages";
import { KnowledgeClient } from "./knowledge-client";
import LinkNoticePage from "./link-notice";
import { isKnowledgeFile } from "./attached-file";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  noteMovedSpace,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

export const generateMetadata = pageTitleMetadata("knowledge");

type Params = { namespace: string; space: string; path?: string[] };
type Search = {
  r?: string | string[];
  view?: string | string[];
  request?: string | string[];
  edit?: string | string[];
};

function singleQuery(value: string | string[] | undefined): string | undefined {
  if (typeof value !== "string") return undefined;
  const trimmed = value.trim();
  return trimmed || undefined;
}

async function redirectFromEntryAddress(
  scope: { namespace: string; space: string },
  requestKey: string,
  requestedSpace: string,
  space: { id: string; slug: string },
) {
  let detail;
  try {
    detail = await call(getKnowledgeRequest, { ...scope, request: requestKey });
  } catch (error) {
    if (error instanceof WebApiError && error.code === "not_found.generic")
      return;
    throw error;
  }
  const key = detail.key ?? detail.id;
  if (
    detail.kind === "approval" ||
    (detail.proposals.length === 0 && detail.words?.erased_at)
  ) {
    const target = webAddress(
      host.bases,
      routePath("request", { ...scope, key }),
    );
    noteMovedSpace(target, requestedSpace, space);
    redirectWithPageQuery(host.bases.web, target.href, await requestAddress(), [
      "r",
      "view",
      "request",
    ]);
  }
  const [only] = detail.proposals;
  if (
    detail.proposals.length !== 1 ||
    only?.action !== "create" ||
    (only.status !== "rejected" && only.status !== "withdrawn")
  )
    return;
  const target = webAddress(host.bases, routePath("knowledge", scope));
  target.searchParams.set("view", "review");
  target.searchParams.set("request", key);
  noteMovedSpace(target, requestedSpace, space);
  redirectWithPageQuery(host.bases.web, target.href, await requestAddress(), [
    "r",
  ]);
}

// The empty page asks for a tool only from a reader with none that can write here.
async function lacksWritingAgent(namespace: string, space: string) {
  try {
    let cursor: string | undefined;
    do {
      const page = await call(listAgents, {
        namespace,
        space: [space],
        connection: ["connected"],
        limit: 100,
        cursor,
      });
      const writes = page.items.some(({ spaces }) =>
        spaces.some(({ id, role }) => id === space && role === "contributor"),
      );
      if (writes) return false;
      cursor = page.next_cursor ?? undefined;
    } while (cursor !== undefined);
    return true;
  } catch (error) {
    // "New entry" still works when the agents can't be read.
    if (error instanceof WebApiError) return false;
    throw error;
  }
}

async function readKnowledgePage(params: Params, search: Search) {
  const [{ frame }, page, timeZone, discovery] = await Promise.all([
    readFrameProjection(),
    readSpacePage({ namespace: params.namespace, space: params.space }),
    readFrameTimeZone(),
    readDiscovery(),
  ]);
  const requestedVersion = parseVersionQuery(search.r);
  const viewQuery = singleQuery(search.view);
  const reviewView = viewQuery === "review";
  const singleHealthSegment =
    params.path?.length === 1 && params.path[0]?.toLowerCase() === "health";
  const healthQueryRedirect =
    (!params.path || params.path.length === 0) && viewQuery === "health";
  if (singleHealthSegment || healthQueryRedirect) {
    return {
      kind: "health-redirect" as const,
      ...page,
    };
  }
  // A request opens here only in the focused view.
  const opensRequest = isReleased("focused_view", page.navigation.released);
  const requestKey = opensRequest ? singleQuery(search.request) : undefined;
  const editQuery = singleQuery(search.edit);
  const startEditing = editQuery === "1";
  const scope = { namespace: page.namespace.slug, space: page.space.slug };
  const resolvedBase = await resolveKnowledgeAddress({
    ...scope,
    segments: params.path ?? [],
    requestedVersion,
    timeZone,
  });
  if (resolvedBase?.mode === "redirect") {
    return { kind: "redirect", ...page, redirect: resolvedBase } as const;
  }
  const segments = params.path ?? [];
  if (!resolvedBase && isKnowledgeFile(segments)) {
    // The file page reads this address and leads on to the file's ID.
    const path = ["knowledge", ...segments].join("/");
    redirectWithPageQuery(
      host.bases.web,
      webAddress(host.bases, routePath("file", { ...scope, path })).href,
      await requestAddress(),
    );
  }
  if (!resolvedBase && requestKey) {
    await redirectFromEntryAddress(scope, requestKey, params.space, page.space);
    notFound();
  }

  const pinPromise =
    isReleased("pins", page.navigation.released) &&
    resolvedBase?.mode === "entry" &&
    !resolvedBase.entry.proposed &&
    !resolvedBase.entry.removed &&
    !resolvedBase.olderVersion?.removal
      ? readRecordPin(
          page.namespace.id,
          page.space.id,
          "entry",
          resolvedBase.entry.id,
          page.namespace.person_id ?? page.space.caller_person,
        )
      : Promise.resolve(undefined);

  const canReadReview =
    resolvedBase &&
    (((page.space.role === "owner" ||
      page.space.role === "admin" ||
      page.space.role === "contributor") &&
      (resolvedBase.mode === "landing" ||
        resolvedBase.mode === "folder" ||
        resolvedBase.mode === "entry")) ||
      ((reviewView || Boolean(requestKey)) &&
        !(resolvedBase.mode === "entry" && resolvedBase.olderVersion)));

  const review = canReadReview
    ? await readKnowledgeReviewData({
        namespace: page.namespace.slug,
        space: page.space.slug,
        root: resolvedBase.root,
        timeZone,
        standing: page.space,
        viewerPersonId: page.namespace.person_id,
        focusRequestKey: requestKey,
        includeAllOpen: reviewView,
        folderPath:
          resolvedBase.mode === "folder" ? resolvedBase.path : undefined,
        stepUpReleased:
          isReleased("step_up", page.navigation.released) &&
          isReleased("short_links", page.navigation.released),
      })
    : undefined;

  const wayToChange =
    resolvedBase?.mode === "entry" &&
    resolvedBase.entry.changeWaiting &&
    (page.space.role === "owner" ||
      page.space.role === "admin" ||
      page.space.role === "contributor")
      ? await readWayToChange({
          ...scope,
          entryId: resolvedBase.entry.id,
          viewerPersonId: page.namespace.person_id,
          opensRequest,
        })
      : undefined;

  if (requestKey && review) {
    const matched = review.proposals.find((p) => p.id === review.focusedKey);
    if (!matched) {
      await redirectFromEntryAddress(
        scope,
        requestKey,
        params.space,
        page.space,
      );
      notFound();
    }
    if (
      !reviewView &&
      resolvedBase?.mode === "entry" &&
      !matched.changes.some((c) => c.entryId === resolvedBase.entry.id)
    ) {
      await redirectFromEntryAddress(
        scope,
        requestKey,
        params.space,
        page.space,
      );
      notFound();
    }
  }

  const resolved =
    resolvedBase && review
      ? { ...resolvedBase, root: review.root }
      : resolvedBase;

  const emptyForWriter =
    !reviewView &&
    resolved?.mode === "landing" &&
    !resolved.root.entries.length &&
    !resolved.root.folders.length &&
    page.namespace.permissions.has("write_content") &&
    Boolean(page.space.role) &&
    page.space.role !== "viewer" &&
    !page.closed;
  const needsTool =
    emptyForWriter && (await lacksWritingAgent(scope.namespace, page.space.id));

  const healthSummary =
    !reviewView && resolved?.mode === "landing"
      ? await readKnowledgeHealthSummary({
          namespaceId: page.namespace.id,
          spaceId: page.space.id,
        })
      : undefined;
  const pin = await pinPromise;
  const readAt = Date.now();

  return {
    kind: "open",
    ...page,
    needsTool,
    resolved,
    review,
    pin,
    wayToChange,
    healthSummary,
    startEditing,
    reviewMode: reviewView && resolved?.mode === "landing",
    openEdit: reviewView && !startEditing ? editQuery : undefined,
    focusedRequestKey: review?.focusedKey ?? requestKey,
    viewer: {
      name: frame.viewer.name,
      initials: frame.viewer.initial,
    },
    webBase: host.bases.web,
    readAt,
    timeZone,
    today: formats(await getLocale(), timeZone).monthDay(readAt),
    discovery,
  } as const;
}

async function KnowledgePage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const [encodedParams, resolvedSearch] = await Promise.all([
    params,
    searchParams,
  ]);
  // Next.js leaves the path percent-encoded, while entries and folders are named decoded.
  const resolvedParams = {
    ...encodedParams,
    path: encodedParams.path?.map(decodeSegment),
  };
  const result = await guardedRead(address, async () => {
    const access = await gate("knowledge");
    if (access.kind === "notice") return { kind: "notice" } as const;
    return readKnowledgePage(resolvedParams, resolvedSearch);
  });
  if (result.kind === "failed") {
    return <SpacePageFailure address={address} detail={result.detail} />;
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "health-redirect") {
    const target = webAddress(
      host.bases,
      routePath(
        "knowledge",
        {
          namespace: result.value.namespace.slug,
          space: result.value.space.slug,
          path: "health",
        },
        readPageRoutes(),
      ),
    );
    noteMovedSpace(target, resolvedParams.space, result.value.space);
    redirectWithPageQuery(host.bases.web, target.href, address, ["view"]);
  }
  if (result.value.kind === "redirect") {
    const path = [
      ...result.value.redirect.path,
      ...(result.value.redirect.history ? ["history"] : []),
    ].join("/");
    const target = webAddress(
      host.bases,
      routePath(
        "knowledge",
        {
          namespace: result.value.namespace.slug,
          space: result.value.space.slug,
          path,
        },
        readPageRoutes(),
      ),
    );
    noteMovedSpace(target, resolvedParams.space, result.value.space);
    redirectWithPageQuery(host.bases.web, target.href, address);
  }

  const {
    namespace,
    space,
    closed,
    navigation,
    resolved,
    review,
    pin,
    wayToChange,
    healthSummary,
    startEditing,
    reviewMode,
    openEdit,
    focusedRequestKey,
    viewer,
    webBase,
    readAt,
    timeZone,
    today,
    needsTool,
    discovery,
  } = result.value;
  // Not the request's address: the space redirect strips `notice` from it.
  const addressKey = viewStateKey(
    ...(resolvedParams.path ?? []),
    parseVersionQuery(resolvedSearch.r),
  );
  const reader = (await requireViewer(address)).userId;
  redirectToCurrentSpace(
    address,
    "knowledge",
    resolvedParams.path?.length
      ? {
          namespace: resolvedParams.namespace,
          space: resolvedParams.space,
          path: resolvedParams.path.join("/"),
        }
      : {
          namespace: resolvedParams.namespace,
          space: resolvedParams.space,
        },
    space,
  );

  const [locale, t] = await Promise.all([getLocale(), getTranslations()]);
  const holdReason = closed === "held" ? space.hold?.sentence : undefined;
  const readOnlyReason = !closed
    ? undefined
    : closed === "archived"
      ? t("web.library.client.archivedSpaceReason", {
          space: `\u2068${space.name}\u2069`,
        })
      : (holdReason ?? t("web.library.client.readOnly"));
  const personalContext:
    { sessionKey: string; access: PersonalContextAccess } | undefined =
    namespace.person_id
      ? {
          sessionKey: `${namespace.person_id}:${space.id}`,
          access:
            space.role === "viewer"
              ? {
                  kind: "read",
                  reason: t("web.library.client.viewerReason", {
                    space: `\u2068${space.name}\u2069`,
                  }),
                }
              : closed
                ? {
                    kind: "clear",
                    reason: holdReason || t("web.library.client.readOnly"),
                  }
                : { kind: "write" },
        }
      : undefined;

  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <MovedAddress
        moved={Boolean(resolved && "moved" in resolved && resolved.moved)}
      />
      <PinUndoScope>
        <KnowledgeClient
          key={viewStateKey(reader, namespace.id, space.id)}
          scene={{
            namespace: namespace.slug,
            namespaceId: namespace.id,
            spaceId: space.id,
            spaceSlug: space.slug,
            navigation,
          }}
          webBase={webBase}
          spaceName={space.name}
          role={space.role}
          closed={closed}
          readOnlyReason={readOnlyReason}
          pin={pin}
          personalContext={personalContext}
          viewer={viewer}
          resolved={resolved}
          address={addressKey}
          reader={reader}
          viewerPersonId={namespace.person_id ?? space.caller_person}
          readAt={readAt}
          timeZone={timeZone}
          review={review}
          wayToChange={wayToChange}
          healthSummary={healthSummary}
          startEditing={startEditing}
          reviewMode={reviewMode}
          openEdit={openEdit}
          focusedRequestKey={focusedRequestKey}
          today={today}
          needsTool={needsTool}
          emailOffered={emailOffered(discovery.capabilities)}
          hostBanner={host.slots.spaceBanner?.(
            slotContext(
              discovery,
              namespace,
              { id: space.id, slug: space.slug },
              locale,
            ),
          )}
        />
      </PinUndoScope>
    </>
  );
}

export default withAreas(
  [
    "ui.charts",
    "comments",
    "ui.diffView",
    "ui.files",
    "knowledge",
    "ui.knowledgeParts",
    "web.knowledgeReview",
    "web.library",
    "web.knowledgeErase",
    "ui.markdownEditor",
    "requests",
    "spaces",
    "web.spaceManage",
    "web.taskFiles",
  ],
  KnowledgePage,
);
