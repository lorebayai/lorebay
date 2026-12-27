import { host } from "@host";
import { notFound } from "next/navigation";
import { pageTitleMetadata } from "../page-metadata";

import { fileVersionParam } from "../../api/files";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { decodePath } from "../../routes/web-address";
import { requestAddress, webAddress } from "../../server/address";
import { redirectWithPageQuery } from "../../server/page-routes";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { readRecordPin } from "../../server/record-pin-read";
import { PinUndoScope } from "../../shell/pin-undo";
import { readFileView } from "../handlers/file-detail";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { FileClient } from "./file-client";
import { FilePanelFailure } from "./file-panel-error";
import { duplicateStoredFileNames, spaceFileTargetPath } from "./files-data";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { readSpacePage, noteMovedSpace, SpacePageFailure } from "./space-page";

export const generateMetadata = pageTitleMetadata("file");

export type FileRouteParams = {
  namespace: string;
  space: string;
  path: string[];
};

async function readFileRoute(
  { namespace, space, path }: FileRouteParams,
  search: URLSearchParams,
) {
  // Route params arrive percent-encoded, and every reader of this path encodes it again.
  const filePath = decodePath(path)?.join("/");
  if (!filePath) notFound();
  const selector = fileVersionParam(search);
  if (!selector?.success) notFound();
  const v = selector.data;

  const [page, detail, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    readFileView({ namespace, space, file: filePath, v }),
    readFrameTimeZone(),
  ]);
  if (
    detail.kind === "open" &&
    (detail.file.space.id !== page.space.id || !detail.file.task)
  )
    notFound();
  const pin =
    detail.kind === "open" && isReleased("pins", page.navigation.released)
      ? await readRecordPin(
          page.namespace.id,
          page.space.id,
          detail.file.link ? "link" : "file",
          detail.file.id,
          page.namespace.person_id ?? page.space.caller_person,
        )
      : undefined;
  return {
    ...detail,
    ...page,
    filePath,
    v,
    pin,
    timeZone,
    readAt: Date.now(),
  };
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
  const { namespace, space, navigation, filePath, v, timeZone, readAt } =
    detail;
  const url = new URL(address, host.bases.web);
  if (detail.kind === "open") {
    const duplicates = duplicateStoredFileNames(detail.siblings ?? []);
    const canonicalPath = spaceFileTargetPath(detail.file, duplicates);
    if (filePath !== canonicalPath || resolved.space !== space.slug) {
      const target = webAddress(
        host.bases,
        routePath("file", {
          namespace: namespace.slug,
          space: space.slug,
          path: canonicalPath,
        }),
      );
      noteMovedSpace(target, resolved.space, space);
      redirectWithPageQuery(host.bases.web, target.href, url.searchParams);
    }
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
      <PinUndoScope>
        <FileClient
          scene={scene}
          webBase={host.bases.web}
          namespaceId={namespace.id}
          reader={namespace.person_id ?? space.caller_person}
          space={{
            name: space.name,
            role: space.role,
            archived: space.state === "archived",
            held: space.held === true,
          }}
          fileId={detail.kind === "open" ? detail.file.id : undefined}
          pin={detail.pin}
          path={url.pathname}
          filePath={filePath}
          version={detail.kind === "open" && detail.notKept ? undefined : v}
          notKept={detail.kind === "open" ? detail.notKept : undefined}
          readAt={readAt}
          timeZone={timeZone}
          layout={layout}
        />
      </PinUndoScope>
    </>
  );
}

async function FilePage({ params }: { params: Promise<FileRouteParams> }) {
  return FileRoute({ params, layout: "page" });
}

export default withAreas(
  ["comments", "files", "goals", "knowledge", "spaces", "tasks"],
  FilePage,
);
