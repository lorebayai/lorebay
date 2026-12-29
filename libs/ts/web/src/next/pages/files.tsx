import { host } from "@host";
import { pageTitleMetadata } from "../page-metadata";

import { requestAddress } from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { FilesClient } from "./files-client";
import { parseFilesQuery, type FilesSearch } from "./files-data";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

export const generateMetadata = pageTitleMetadata("files");

type Params = { namespace: string; space: string };

async function readFilesRoute(scope: Params, search: FilesSearch) {
  const query = parseFilesQuery(search);
  const [page, timeZone, discovery] = await Promise.all([
    readSpacePage(scope),
    readFrameTimeZone(),
    readDiscovery(),
  ]);
  return {
    kind: "open",
    ...page,
    query,
    timeZone,
    searchRanking: discovery.capabilities.search_ranking,
    readAt: Date.now(),
  } as const;
}

async function FilesPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<FilesSearch>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("files");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [scope, search] = await Promise.all([params, searchParams]);
    return readFilesRoute(scope, search);
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const {
    namespace,
    space,
    closed,
    navigation,
    query,
    readAt,
    searchRanking,
    timeZone,
  } = result.value;
  redirectToCurrentSpace(address, "files", await params, space);

  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <FilesClient
        key={viewStateKey(namespace.id, space.id)}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        reader={namespace.person_id ?? space.caller_person}
        space={{ name: space.name, role: space.role, closed }}
        query={query}
        readAt={readAt}
        searchRanking={searchRanking}
        timeZone={timeZone}
      />
    </>
  );
}

export default withAreas(
  [
    "comments",
    "web.fileAttribution",
    "files",
    "ui.fileWidgets",
    "ui.goals",
    "ui.knowledge",
    "web.requests",
    "spaces",
    "web.tasks",
    "ui.widgetPatterns",
    "ui.widgets",
  ],
  FilesPage,
);
