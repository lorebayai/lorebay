import { host } from "@host";
import { notFound, redirect } from "next/navigation";

import { fileVersionParam } from "../../api/files";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { readFileView } from "../handlers/file-detail";
import { DrawnNamespace } from "../layouts/current-namespace";
import { FileClient, FileUnavailable } from "./file-client";
import { FilePanelFailure } from "./file-panel-error";
import { duplicateStoredFileNames, spaceFileTargetPath } from "./files-data";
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
  const selector = fileVersionParam(search);
  if (!selector?.success) notFound();
  const v = selector.data;

  const [page, detail, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    readFileView({ namespace, space, file: rawPath, v }),
    readFrameTimeZone(),
  ]);
  if (
    detail.kind === "open" &&
    (detail.file.space.id !== page.space.id || !detail.file.task)
  )
    notFound();
  return { ...detail, ...page, rawPath, v, timeZone, readAt: Date.now() };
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
  const detail = result.value;
  const { namespace, space, navigation, rawPath, v, timeZone, readAt } = detail;
  const url = new URL(address, host.bases.web);
  if (detail.kind === "open") {
    const duplicates = duplicateStoredFileNames(detail.siblings ?? []);
    const canonicalPath = spaceFileTargetPath(detail.file, duplicates);
    if (rawPath !== canonicalPath) {
      const target = webAddress(
        host.bases,
        routePath("file", {
          namespace: namespace.slug,
          space: space.slug,
          path: canonicalPath,
        }),
      );
      target.search = url.search;
      redirect(target.href);
    }
    redirectToCurrentSpace(
      address,
      "file",
      { ...resolved, path: canonicalPath },
      space.slug,
    );
  }
  const scene = {
    namespace: namespace.slug,
    spaceId: space.id,
    spaceSlug: space.slug,
    navigation,
  };

  return (
    <>
      {layout === "page" && (
        <DrawnNamespace id={namespace.id} address={address} />
      )}
      {detail.kind === "erased" ? (
        <FileUnavailable
          scene={scene}
          webBase={host.bases.web}
          layout={layout}
          version={"number" in detail ? String(detail.number) : v}
          tombstone={detail.tombstone}
        />
      ) : (
        <FileClient
          scene={scene}
          webBase={host.bases.web}
          reader={namespace.person_id ?? space.caller_person}
          path={url.pathname}
          filePath={rawPath}
          version={v}
          readAt={readAt}
          timeZone={timeZone}
          layout={layout}
        />
      )}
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
