"use client";

import { useRouter } from "next/navigation";

import type { FileDetail } from "../../api/files";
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
import { ageText } from "../../views/spaces/requests/request";
import { sizeText } from "../../views/spaces/tasks/task-page/files-model";
import {
  linkAudienceText,
  spaceActor,
  spaceFileHref,
  spaceFilesHref,
  spaceFileKindLabel,
} from "./files-data";
import { useTasksPhone } from "./tasks-loading";

const noop = () => {};
const refusedAction = (): FileActionResult => ({
  kind: "refused",
  message: "That change isn’t available here.",
});

export function FileClient({
  scene,
  webBase,
  reader,
  file,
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
  readAt: number;
  timeZone: string;
  layout: "page" | "panel";
}) {
  const router = useRouter();
  const phone = useTasksPhone();

  const filesHref = spaceFilesHref(webBase, scene);
  const allFilesHref = filesHref ? `${filesHref}?view=all` : undefined;
  const tasksHref = sceneRouteHref(webBase, scene, "tasks");
  const targetPath = file.link ? file.key : file.name;
  const recordHref = spaceFileHref(webBase, scene, targetPath) ?? "";
  const taskHref = file.task
    ? sceneRouteHref(webBase, scene, "task", file.task.key)
    : undefined;
  const created = noticeDate(file.created_at, timeZone, readAt);
  const actor = spaceActor(file.agent_name);

  const roleLabel = file.link
    ? file.link.role === "evidence"
      ? "Evidence"
      : file.link.role === "produced"
        ? "Produced"
        : file.link.role === "used"
          ? "Used"
          : undefined
    : file.role === "requested"
      ? "Requested"
      : file.role === "supporting"
        ? "Supporting"
        : undefined;

  const record: FileViewRecord = {
    id: file.id,
    href: recordHref,
    title: file.title,
    filename: file.link ? file.key : file.name,
    kind: file.link ? "Link" : spaceFileKindLabel(file.kind),
    role: roleLabel,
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
        status: file.link.status ?? "",
        statusAge: file.link.status_at
          ? ageText(
              Math.max(
                0,
                Math.floor((readAt - Date.parse(file.link.status_at)) / 60_000),
              ),
            )
          : undefined,
        access: linkAudienceText(file.link.audience),
        task:
          file.task && taskHref
            ? { title: file.task.title, key: file.task.key, href: taskHref }
            : { title: "", key: "", href: "" },
        sampleCopy: file.link.version ? [file.link.version] : [],
        reporters: [],
      }
    : undefined;

  const downloadUrl = new URL(
    `${webBase.replace(/\/+$/u, "")}/web/downloads/${encodeURIComponent(file.id)}`,
  );
  downloadUrl.search = new URLSearchParams({
    namespace: scene.namespace,
    space: scene.spaceSlug,
  }).toString();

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
      files={[record]}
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
      onAddress={noop}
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
              window.location.assign(downloadUrl.href);
            }
      }
      onAction={refusedAction}
      onReportLink={refusedAction}
    />
  );
}
