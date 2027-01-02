import { host } from "@host";
import { notFound } from "next/navigation";
import { pageTitleMetadata } from "../page-metadata";

import { fileSelection, getSpaceFile } from "../../api/files";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { decodePath } from "../../routes/web-address";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { redirectWithPageQuery } from "../../server/page-routes";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { readRecordPin } from "../../server/record-pin-read";
import { PinUndoScope } from "../../shell/pin-undo";
import { readFileVersion } from "../handlers/file-version";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { FileClient } from "./file-client";
import { FilePanelFailure } from "./file-panel-error";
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
  const selection = fileSelection(search);
  if (!selection) notFound();

  const [page, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    readFrameTimeZone(),
  ]);
  const read = (v?: string) =>
    call(getSpaceFile, {
      namespace: page.namespace.id,
      space: page.space.id,
      file: filePath,
      v,
    });
  const initial = await readFileVersion(read, selection.v, {
    keepErased: !selection.compare,
  });
  let { file } = initial;
  const { newest } = initial;
  if (
    "tombstone" in file &&
    selection.compare &&
    isReleased("previews", page.navigation.released)
  ) {
    const [from, to] = selection.compare.split("..");
    ({ file } = await readFileVersion(read, to));
    if ("tombstone" in file) ({ file } = await readFileVersion(read, from));
  }
  const live = !("tombstone" in file) && "space" in file ? file : undefined;
  if (live && live.space.id !== page.space.id) notFound();
  const pin =
    live && isReleased("pins", page.navigation.released)
      ? await readRecordPin(
          page.namespace.id,
          page.space.id,
          live.link ? "link" : "file",
          live.id,
          page.namespace.person_id ?? page.space.caller_person,
        )
      : undefined;
  return {
    kind: "file" as const,
    ...page,
    filePath,
    fileId: live?.id ?? newest?.id,
    selection,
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
  const {
    namespace,
    space,
    navigation,
    filePath,
    selection,
    timeZone,
    readAt,
  } = detail;
  const url = new URL(address, host.bases.web);
  const { fileId } = detail;
  if (fileId) {
    const canonicalPath = fileId;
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
          key={JSON.stringify([namespace.id, space.id, filePath, selection])}
          scene={scene}
          webBase={host.bases.web}
          namespaceId={namespace.id}
          reader={namespace.person_id ?? space.caller_person}
          space={{
            name: space.name,
            role: space.role,
            closed: result.value.closed,
          }}
          fileId={fileId}
          pin={detail.pin}
          path={url.pathname}
          filePath={filePath}
          selection={selection}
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
  [
    "comments",
    "files",
    "goals",
    "knowledge",
    "ui.knowledgeParts",
    "spaces",
    "tasks",
    "ui.diffView",
  ],
  FilePage,
);
