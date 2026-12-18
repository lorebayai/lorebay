import { host } from "@host";

import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import {
  parseVersionQuery,
  resolveKnowledgeAddress,
} from "../../server/knowledge";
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
type Search = { r?: string | string[] };

async function readKnowledgePage(params: Params, search: Search) {
  const [page, timeZone] = await Promise.all([
    readSpacePage({ namespace: params.namespace, space: params.space }),
    readFrameTimeZone(),
  ]);
  const resolved = await resolveKnowledgeAddress({
    namespace: page.namespace.slug,
    space: page.space.slug,
    segments: params.path ?? [],
    requestedVersion: parseVersionQuery(search.r),
    timeZone,
  });
  const knowledgeUrl = webAddress(
    host.bases,
    routePath("knowledge", {
      namespace: page.namespace.slug,
      space: page.space.slug,
    }),
  ).href;
  return {
    kind: "open",
    ...page,
    resolved,
    webBase: host.bases.web,
    today: noticeDate(new Date().toISOString(), timeZone),
    emptyPrompt: `Propose Knowledge entries for ${page.space.name} from our existing docs: ${knowledgeUrl}`,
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
    webBase,
    today,
    emptyPrompt,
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
        resolved={resolved}
        emptyPrompt={emptyPrompt}
        today={today}
      />
    </>
  );
}
