import { host } from "@host";

import { listSpaceFiles } from "../../api/files";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { FilesClient } from "./files-client";
import { parseFilesQuery, type FilesSearch } from "./files-data";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

type Params = { namespace: string; space: string };

async function readFilesPage(scope: Params, search: FilesSearch) {
  const query = parseFilesQuery(search);
  const [page, answer, timeZone] = await Promise.all([
    readSpacePage(scope),
    call(listSpaceFiles, {
      ...scope,
      task: query.task,
      name: query.name,
      limit: 50,
    }),
    readFrameTimeZone(),
  ]);
  return {
    kind: "open",
    ...page,
    query,
    answer,
    readAt: Date.now(),
    timeZone,
  } as const;
}

export default async function FilesPage({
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
    return readFilesPage(scope, search);
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const { namespace, space, navigation, query, answer, readAt, timeZone } =
    result.value;
  redirectToCurrentSpace(address, "files", await params, space.slug);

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
        space={{ name: space.name, role: space.role }}
        query={query}
        first={answer}
        readAt={readAt}
        timeZone={timeZone}
      />
    </>
  );
}
