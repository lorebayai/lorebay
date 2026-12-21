import { host } from "@host";
import { Button } from "@lorebay/ui/button";
import { ErrorState } from "@lorebay/ui/error-state";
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
  spaceFilesHref,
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

async function readFileRoute(
  { namespace, space, path }: FileRouteParams,
  search: URLSearchParams,
) {
  const rawPath = path.join("/");
  if (!rawPath) notFound();
  const versions = search.getAll("v");
  const v = versions[0];
  if (
    versions.length > 1 ||
    (v !== undefined &&
      (!/^[1-9][0-9]{0,18}$/u.test(v) || BigInt(v) > 9223372036854775807n))
  )
    notFound();

  const [page, file, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    call(getSpaceFile, { namespace, space, file: rawPath, v }),
    readFrameTimeZone(),
  ]);
  if ("tombstone" in file) return { kind: "erased", ...page, file } as const;
  if (file.space.id !== page.space.id || !file.task) notFound();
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
    return readFileRoute(
      resolved,
      new URL(address, host.bases.web).searchParams,
    );
  });
  if (result.kind === "failed")
    return layout === "panel" ? (
      <FilePanelFailure detail={result.detail} />
    ) : (
      <SpacePageFailure address={address} detail={result.detail} />
    );
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "erased") {
    const { file, namespace, space, navigation } = result.value;
    const files = spaceFilesHref(host.bases.web, {
      namespace: namespace.slug,
      spaceId: space.id,
      spaceSlug: space.slug,
      navigation,
    });
    return (
      <>
        {layout === "page" && (
          <DrawnNamespace id={namespace.id} address={address} />
        )}
        <ErrorState
          variant="generic"
          headingLevel={layout === "panel" ? 2 : 1}
          title={`File v${String(file.number)}`}
          detail={[file.tombstone]}
          back={
            files && <Button render={<a href={files} />}>Back to Files</Button>
          }
        />
      </>
    );
  }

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
