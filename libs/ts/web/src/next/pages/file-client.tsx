"use client";

import { useRouter } from "next/navigation";

import type { FileDetail, SpaceFileSummary } from "../../api/files";
import {
  sceneRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { noticeDate } from "../../tables/notice-change";
import type { FileViewRecord } from "../../views/spaces/files/file-view/file-record";
import {
  FileView,
  type FileActionResult,
} from "../../views/spaces/files/file-view/file-view";
import type { LinkCardRecord } from "../../views/spaces/files/link-card/link-card-view";
import { sizeText } from "../../views/spaces/tasks/task-page/files-model";
import {
  duplicateStoredFileNames,
  fileBasename,
  linkAudienceText,
  spaceActor,
  spaceFileDownloadHref,
  spaceFileHref,
  spaceFileTargetPath,
  spaceFilesHref,
  spaceFileKindLabel,
} from "./files-data";
import { useTasksPhone } from "./tasks-loading";

const noop = () => {};
const refusedAction = (): FileActionResult => ({
  kind: "refused",
  message: "That change isn’t available here.",
});

function roleLabelOf(file: SpaceFileSummary): string | undefined {
  if (file.link) {
    return file.link.role === "evidence"
      ? "Evidence"
      : file.link.role === "produced"
        ? "Produced"
        : file.link.role === "used"
          ? "Used"
          : undefined;
  }
  return file.role === "requested"
    ? "Requested"
    : file.role === "supporting"
      ? "Supporting"
      : undefined;
}

function siblingFileRecord(
  sibling: SpaceFileSummary,
  timeZone: string,
  readAt: number,
): FileViewRecord {
  return {
    id: sibling.id,
    href: "",
    title: sibling.title,
    filename: sibling.link
      ? (URL.parse(sibling.link.address)?.host ?? "")
      : fileBasename(sibling.name),
    kind: sibling.link ? "Link" : spaceFileKindLabel(sibling.kind),
    role: roleLabelOf(sibling),
    scanReason:
      !sibling.link && sibling.scanned === false
        ? "Lorebay doesn’t extract text from this file, so it can’t check it for secrets."
        : undefined,
    description: sibling.summary,
    versions: [
      {
        number: 1,
        basis: 1,
        date: noticeDate(sibling.created_at, timeZone, readAt),
        size: sibling.link
          ? ""
          : sibling.size !== undefined
            ? sizeText(sibling.size)
            : "",
        author: spaceActor(sibling.agent_name),
      },
    ],
  };
}

export function FileClient({
  scene,
  webBase,
  reader,
  file,
  siblings,
  readAt,
  timeZone,
  layout,
}: {
  scene: {
    namespace: string;
    spaceId: string;
    spaceSlug: string;
    navigation: RouteNavigation;
  };
  webBase: string;
  reader: string;
  file: FileDetail;
  siblings?: readonly SpaceFileSummary[];
  readAt: number;
  timeZone: string;
  layout: "page" | "panel";
}) {
  const router = useRouter();
  const phone = useTasksPhone();

  const siblingList =
    siblings && siblings.some(({ id }) => id === file.id) ? siblings : [file];
  const duplicates = duplicateStoredFileNames(siblingList);

  const filesHref = spaceFilesHref(webBase, scene);
  const allFilesHref = filesHref ? `${filesHref}?view=all` : undefined;
  const tasksHref = sceneRouteHref(webBase, scene, "tasks");
  const targetPath = spaceFileTargetPath(file, duplicates);
  const recordHref = spaceFileHref(webBase, scene, targetPath) ?? "";
  const taskHref = file.task
    ? sceneRouteHref(webBase, scene, "task", file.task.key)
    : undefined;
  const created = noticeDate(file.created_at, timeZone, readAt);
  const actor = spaceActor(file.agent_name);

  const record: FileViewRecord = {
    id: file.id,
    href: recordHref,
    title: file.title,
    filename: file.link
      ? (URL.parse(file.link.address)?.host ?? "")
      : fileBasename(file.name),
    kind: file.link ? "Link" : spaceFileKindLabel(file.kind),
    role: roleLabelOf(file),
    scanReason:
      !file.link && file.scanned === false
        ? "Lorebay doesn’t extract text from this file, so it can’t check it for secrets."
        : undefined,
    task:
      file.task && taskHref
        ? { key: file.task.key, title: file.task.title, href: taskHref }
        : undefined,
    description: file.summary,
    text: file.link ? undefined : file.text,
    versions: [
      {
        number: 1,
        basis: 1,
        date: created,
        size: file.link
          ? ""
          : file.size !== undefined
            ? sizeText(file.size)
            : "",
        author: actor,
      },
    ],
  };

  const fileRecords = siblingList.map((item) =>
    item.id === file.id ? record : siblingFileRecord(item, timeZone, readAt),
  );
  const hrefById = new Map<string, string>();
  for (const item of siblingList) {
    const href = spaceFileHref(
      webBase,
      scene,
      spaceFileTargetPath(item, duplicates),
    );
    if (href) hrefById.set(item.id, href);
  }

  const linkStatusDate = file.link?.status_at
    ? noticeDate(file.link.status_at, timeZone, readAt)
    : undefined;
  const linkStatusDays = file.link?.status_at
    ? Math.floor((readAt - Date.parse(file.link.status_at)) / 86_400_000)
    : 0;

  const linkCard: LinkCardRecord | undefined = file.link
    ? {
        id: file.id,
        recordHref,
        version: 1,
        title: file.link.title ?? file.title,
        href: file.link.address,
        host: URL.parse(file.link.address)?.host ?? "",
        source: file.link.source ?? "",
        kind: file.link.source_kind ?? "",
        author: actor,
        sponsor: file.link.recorded_for_name,
        date: created,
        summary: file.summary ?? "",
        live: file.link.version === "live",
        versionLabel:
          file.link.version && file.link.version !== "live"
            ? file.link.version
            : undefined,
        status: file.link.status
          ? linkStatusDate
            ? `${file.link.status}, as of ${linkStatusDate}`
            : file.link.status
          : linkStatusDate
            ? `As of ${linkStatusDate}`
            : "",
        statusAge:
          file.link.status_at && linkStatusDays > 7
            ? `${String(linkStatusDays)} days ago`
            : undefined,
        access: linkAudienceText(file.link.audience),
        task:
          file.task && taskHref
            ? { title: file.task.title, key: file.task.key, href: taskHref }
            : { title: "", key: "", href: "" },
        sampleCopy: [],
        reporters: [],
      }
    : undefined;

  const downloadHref = spaceFileDownloadHref(webBase, scene, file.id);

  return (
    <FileView
      namespace={scene.namespace}
      spaceId={scene.spaceId}
      spaceSlug={scene.spaceSlug}
      navigation={scene.navigation}
      webBase={webBase}
      phone={phone}
      paneHeader={layout === "panel"}
      state="ready"
      address={{ record: file.id }}
      files={fileRecords}
      permissions={{}}
      link={linkCard}
      mayReportLink={false}
      showVersions={false}
      viewer={reader}
      allFilesHref={allFilesHref}
      tasksHref={tasksHref}
      onNavigate={(href) => {
        router.push(href);
      }}
      onAddress={(next) => {
        if (next.record === file.id) return;
        const target = hrefById.get(next.record);
        if (target) router.push(target);
      }}
      onDialog={noop}
      onRetry={() => {
        router.refresh();
      }}
      onBack={() => {
        router.back();
      }}
      onDownload={
        file.link
          ? undefined
          : () => {
              window.location.assign(downloadHref);
            }
      }
      onAction={refusedAction}
      onReportLink={refusedAction}
    />
  );
}
