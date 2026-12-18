import { host } from "@host";
import { notFound } from "next/navigation";

import { requestAddress } from "../../server/address";
import { readFrameProjection, readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import {
  parseVersionQuery,
  resolveKnowledgeAddress,
  type ResolvedKnowledge,
} from "../../server/knowledge";
import { readKnowledgeReviewData } from "../../server/knowledge-review";
import { viewStateKey } from "../../shell/route-navigation";
import { noticeDate } from "../../tables/notice-change";
import { DrawnNamespace } from "../layouts/current-namespace";
import { KnowledgeClient } from "./knowledge-client";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

type Params = { namespace: string; space: string; path?: string[] };
type Search = {
  r?: string | string[];
  view?: string | string[];
  request?: string | string[];
};

function singleQuery(value: string | string[] | undefined): string | undefined {
  if (typeof value !== "string") return undefined;
  const trimmed = value.trim();
  return trimmed || undefined;
}

async function readKnowledgePage(params: Params, search: Search) {
  const [{ frame }, page, timeZone] = await Promise.all([
    readFrameProjection(),
    readSpacePage({ namespace: params.namespace, space: params.space }),
    readFrameTimeZone(),
  ]);
  const requestedVersion = parseVersionQuery(search.r);
  const reviewView = singleQuery(search.view) === "review";
  const requestKey = singleQuery(search.request);
  const resolvedBase = await resolveKnowledgeAddress({
    namespace: page.namespace.slug,
    space: page.space.slug,
    segments: params.path ?? [],
    requestedVersion,
    timeZone,
  });

  const canReadReview =
    ((page.space.role === "owner" || page.space.role === "admin") &&
      resolvedBase.mode === "landing") ||
    ((reviewView || Boolean(requestKey)) &&
      !(resolvedBase.mode === "entry" && resolvedBase.olderVersion));

  const review = canReadReview
    ? await readKnowledgeReviewData({
        namespace: page.namespace.slug,
        space: page.space.slug,
        root: resolvedBase.root,
        timeZone,
        viewerPersonId: page.namespace.person_id,
        focusRequestKey: requestKey,
        includeAllOpen: reviewView,
      })
    : undefined;

  if (requestKey && review) {
    const matched = review.proposals.find((p) => p.id === requestKey);
    if (!matched) notFound();
    if (
      !reviewView &&
      resolvedBase.mode === "entry" &&
      !matched.changes.some((c) => c.entryId === resolvedBase.entry.id)
    ) {
      notFound();
    }
  }

  const resolved: ResolvedKnowledge = review
    ? { ...resolvedBase, root: review.root }
    : resolvedBase;

  return {
    kind: "open",
    ...page,
    resolved,
    review,
    reviewMode: reviewView && resolved.mode === "landing",
    focusedRequestKey: requestKey,
    viewer: {
      name: frame.viewer.name,
      initials: frame.viewer.initial,
    },
    webBase: host.bases.web,
    today: noticeDate(new Date().toISOString(), timeZone),
  } as const;
}

export default async function KnowledgePage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const [resolvedParams, resolvedSearch] = await Promise.all([
    params,
    searchParams,
  ]);
  const result = await guardedRead(address, async () => {
    const access = await gate("knowledge");
    if (access.kind === "notice") return { kind: "notice" } as const;
    return readKnowledgePage(resolvedParams, resolvedSearch);
  });
  if (result.kind === "failed") {
    return <SpacePageFailure address={address} detail={result.detail} />;
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const {
    namespace,
    space,
    navigation,
    resolved,
    review,
    reviewMode,
    focusedRequestKey,
    viewer,
    webBase,
    today,
  } = result.value;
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
    space.slug,
  );

  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <KnowledgeClient
        key={viewStateKey(namespace.id, space.id)}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={webBase}
        spaceName={space.name}
        role={space.role ?? null}
        viewer={viewer}
        resolved={resolved}
        review={review}
        reviewMode={reviewMode}
        focusedRequestKey={focusedRequestKey}
        today={today}
      />
    </>
  );
}
