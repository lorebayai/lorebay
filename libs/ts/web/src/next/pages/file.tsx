import { host } from "@host";
import { notFound, redirect } from "next/navigation";

import { getSpaceFile, listSpaceFiles } from "../../api/files";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { FileClient } from "./file-client";
import { FilePanelFailure } from "./file-panel-error";
import {
  duplicateStoredFileNames,
  isFileKeyOrId,
  spaceFileTargetPath,
} from "./files-data";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

export type FileRouteParams = {
  namespace: string;
  space: string;
  path: string[];
};

async function readFileRoute({ namespace, space, path }: FileRouteParams) {
  const rawPath = path.join("/");
  if (!rawPath) notFound();

  if (isFileKeyOrId(rawPath)) {
    const [page, file, timeZone] = await Promise.all([
      readSpacePage({ namespace, space }),
      call(getSpaceFile, { namespace, space, file: rawPath }),
      readFrameTimeZone(),
    ]);
    if ("tombstone" in file || file.space.id !== page.space.id || !file.task)
      notFound();
    const taskFiles = await call(listSpaceFiles, {
      namespace,
      space,
      task: file.task.key,
      limit: 1,
    });
    const siblings = taskFiles.items[0]?.files ?? [file];
    return {
      kind: "open",
      ...page,
      file,
      siblings,
      rawPath,
      readAt: Date.now(),
      timeZone,
    } as const;
  }

  const [page, listed, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    call(listSpaceFiles, { namespace, space, name: rawPath, limit: 1 }),
    readFrameTimeZone(),
  ]);
  const summary = listed.items[0]?.files.find(
    (item) => !item.link && item.name === rawPath,
  );
  if (!summary) notFound();

  const file = await call(getSpaceFile, {
    namespace,
    space,
    file: summary.id,
  });
  if (
    "tombstone" in file ||
    file.space.id !== page.space.id ||
    !file.task ||
    file.link ||
    file.name !== rawPath
  )
    notFound();

  const taskFiles = await call(listSpaceFiles, {
    namespace,
    space,
    task: file.task.key,
    limit: 1,
  });
  const siblings = taskFiles.items[0]?.files ?? [file];

  return {
    kind: "open",
    ...page,
    file,
    siblings,
    rawPath,
    readAt: Date.now(),
    timeZone,
  } as const;
}

export async function FileRoute({
  params,
  layout,
}: {
  params: Promise<FileRouteParams>;
  layout: "page" | "panel";
}) {
  const address = await requestAddress();
  const resolved = await params;
  const result = await guardedRead(address, async () => {
    const access = await gate("file");
    if (access.kind === "notice") return { kind: "notice" } as const;
    return readFileRoute(resolved);
  });
  if (result.kind === "failed")
    return layout === "panel" ? (
      <FilePanelFailure detail={result.detail} />
    ) : (
      <SpacePageFailure address={address} detail={result.detail} />
    );
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const {
    namespace,
    space,
    navigation,
    file,
    siblings,
    rawPath,
    readAt,
    timeZone,
  } = result.value;

  const duplicates = duplicateStoredFileNames(siblings);
  const canonicalPath = spaceFileTargetPath(file, duplicates);
  if (rawPath !== canonicalPath) {
    const target = webAddress(
      host.bases,
      routePath("file", {
        namespace: namespace.slug,
        space: space.slug,
        path: canonicalPath,
      }),
    );
    target.search = new URL(address, host.bases.web).search;
    redirect(target.href);
  }
  redirectToCurrentSpace(
    address,
    "file",
    { ...resolved, path: canonicalPath },
    space.slug,
  );

  return (
    <>
      {layout === "page" && (
        <DrawnNamespace id={namespace.id} address={address} />
      )}
      <FileClient
        key={viewStateKey(namespace.id, space.id, file.id)}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        reader={namespace.person_id ?? space.caller_person}
        file={file}
        siblings={siblings}
        readAt={readAt}
        timeZone={timeZone}
        layout={layout}
      />
    </>
  );
}

export default async function FilePage({
  params,
}: {
  params: Promise<FileRouteParams>;
}) {
  return FileRoute({ params, layout: "page" });
}
