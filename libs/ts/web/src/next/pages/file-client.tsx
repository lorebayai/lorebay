"use client";

import { useLocale } from "#translator";
import { Button } from "@lorebay/ui/button";
import { ErrorState } from "@lorebay/ui/error-state";
import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { usePathname, useRouter, useSearchParams } from "next/navigation";

import {
  fileVersionParam,
  type FileDetail,
  type FileVersion,
  type SpaceFileSummary,
} from "../../api/files";
import {
  sceneRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { useAppRefresh } from "../../shell/navigation";
import { noticeDate } from "../../tables/notice-change";
import type {
  FileCopy,
  FileViewRecord,
} from "../../views/spaces/files/file-view/file-record";
import {
  FileView,
  type FileActionResult,
} from "../../views/spaces/files/file-view/file-view";
import type { LinkCardRecord } from "../../views/spaces/files/link-card/link-card-view";
import { sizeText } from "../../views/spaces/tasks/task-page/files-model";
import {
  duplicateStoredFileNames,
  fileBasename,
  fileVersionHref,
  isSameSpacePanelHref,
  linkAudienceText,
  spaceActor,
  spaceFileDownloadHref,
  spaceFileHref,
  spaceFileTargetPath,
  spaceFilesHref,
  spaceFileKindLabel,
  spaceFileRoleLabel,
} from "./files-data";
import { useSpacePanelKept } from "../layouts/space-panel";
import FileLoading from "./file-loading";
import FilePanelLoading from "./file-panel-loading";
import type { readFileView } from "../handlers/file-detail";
import { useFreshRead } from "./use-fresh-read";
import { usePhone } from "./use-phone";

type FileScene = {
  namespace: string;
  spaceId: string;
  spaceSlug: string;
  navigation: RouteNavigation;
};

const noop = () => {};
const refusedAction = (): FileActionResult => ({
  kind: "refused",
  message: "That change isn’t available here.",
});

function siblingFileRecord(
  locale: string,
  sibling: SpaceFileSummary,
  href: string,
  timeZone: string,
  readAt: number,
): FileViewRecord {
  return {
    id: sibling.id,
    href,
    title: sibling.title,
    filename: sibling.link
      ? (URL.parse(sibling.link.address)?.host ?? "")
      : fileBasename(sibling.name),
    kind: sibling.link ? "Link" : spaceFileKindLabel(sibling.kind),
    role: spaceFileRoleLabel(sibling),
    scanReason:
      !sibling.link && sibling.scanned === false
        ? "Lorebay doesn’t extract text from this file, so it can’t check it for secrets."
        : undefined,
    description: sibling.summary,
    versions: [
      {
        number: sibling.version ?? 1,
        basis: 1,
        date: noticeDate(locale, sibling.created_at, timeZone, readAt),
        size: sibling.link
          ? ""
          : sibling.size !== undefined
            ? sizeText(locale, sibling.size)
            : "",
        author: {
          ...spaceActor(sibling.agent_name),
          harness: sibling.agent_vendor?.name,
        },
      },
    ],
  };
}

function versionCopy(
  locale: string,
  version: FileVersion,
  href: string,
  timeZone: string,
  readAt: number,
): FileCopy {
  const { number } = version;
  const address = fileVersionHref(href, number);
  if ("tombstone" in version) {
    return {
      number,
      basis: 1,
      date: "",
      size: "",
      author: { name: "" },
      tombstone: version.tombstone,
      href: address,
    };
  }
  const { author } = version;
  return {
    number,
    basis: 1,
    date: noticeDate(locale, version.created_at, timeZone, readAt),
    size: sizeText(locale, version.size),
    author: { ...spaceActor(author.name), harness: author.vendor?.name },
    state: version.state,
    scanned: version.scanned,
    href: address,
  };
}

export function FileUnavailable({
  scene,
  webBase,
  layout,
  version,
  tombstone,
}: {
  scene: FileScene;
  webBase: string;
  layout: "page" | "panel";
  version?: string;
  tombstone?: string;
}) {
  const files = spaceFilesHref(webBase, scene);
  return (
    <ErrorState
      variant="generic"
      headingLevel={layout === "panel" ? 2 : 1}
      title={version ? `File v${version}` : "File unavailable"}
      detail={[tombstone ?? "This file couldn’t be read."]}
      back={files && <Button render={<a href={files} />}>Back to Files</Button>}
    />
  );
}

export function FileClient({
  path,
  filePath,
  version,
  ...props
}: {
  path: string;
  filePath: string;
  version?: string;
  scene: FileScene;
  webBase: string;
  reader: string;
  readAt: number;
  timeZone: string;
  layout: "page" | "panel";
}) {
  const currentPath = usePathname();
  const selector = fileVersionParam(useSearchParams());
  const { panelOpen } = useSpacePanelKept();
  const active =
    (props.layout === "page" && panelOpen) ||
    (currentPath === path && selector?.success && selector.data === version);
  const { scene, webBase, readAt } = props;
  const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/file-detail`);
  url.search = new URLSearchParams({
    namespace: scene.namespace,
    space: scene.spaceSlug,
    file: filePath,
    ...(version && { v: version }),
  }).toString();
  const detail = useFreshRead(
    active ? url.href : undefined,
    readAt,
    async (signal): Promise<Awaited<ReturnType<typeof readFileView>>> => {
      const response = await fetch(url, { signal, cache: "no-store" });
      if (!response.ok) throw new Error("Couldn’t read this file.");
      return (await response.json()) as Awaited<
        ReturnType<typeof readFileView>
      >;
    },
  );
  if (!active) return null;
  if (detail === undefined)
    return props.layout === "panel" ? <FilePanelLoading /> : <FileLoading />;
  if (!detail || detail.kind === "erased") {
    return (
      <FileUnavailable
        {...props}
        version={detail && "number" in detail ? String(detail.number) : version}
        tombstone={detail?.tombstone}
      />
    );
  }
  return (
    <FileDetailView {...props} file={detail.file} siblings={detail.siblings} />
  );
}

function FileDetailView({
  scene,
  webBase,
  reader,
  file,
  siblings,
  readAt,
  timeZone,
  layout,
}: {
  scene: FileScene;
  webBase: string;
  reader: string;
  file: FileDetail;
  siblings?: readonly SpaceFileSummary[];
  readAt: number;
  timeZone: string;
  layout: "page" | "panel";
}) {
  const locale = useLocale();
  const router = useRouter();
  const refresh = useAppRefresh();
  const { panelOpen } = useSpacePanelKept();
  const sidePanelPhone = useSidePanelPhone();
  const pagePhone = usePhone();
  const inPanel = layout === "panel";
  const phone = inPanel ? sidePanelPhone : pagePhone;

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
  const created = noticeDate(locale, file.created_at, timeZone, readAt);
  const actor = {
    ...spaceActor(file.agent_name),
    harness: file.agent_vendor?.name,
  };
  const selected = file.versions.find(({ number }) => number === file.version);
  const sponsor =
    selected && "author" in selected ? selected.author.for.name : undefined;

  const record: FileViewRecord = {
    id: file.id,
    href: recordHref,
    title: file.title,
    filename: file.link
      ? (URL.parse(file.link.address)?.host ?? "")
      : fileBasename(file.name),
    kind: file.link ? "Link" : spaceFileKindLabel(file.kind),
    role: spaceFileRoleLabel(file),
    scanReason:
      !file.link && file.scanned === false
        ? "Lorebay doesn’t extract text from this file, so it can’t check it for secrets."
        : undefined,
    task:
      file.task && taskHref
        ? {
            key: file.task.key,
            title: file.task.title,
            href: taskHref,
            sponsor,
          }
        : undefined,
    description: file.summary,
    text: file.link ? undefined : file.text,
    hiddenRuns: file.hidden_runs,
    textCut: file.text_cut,
    versions: file.link
      ? [
          {
            number: 1,
            basis: 1,
            date: created,
            size: "",
            author: actor,
            state: file.state,
          },
        ]
      : file.versions.map((version) =>
          versionCopy(locale, version, recordHref, timeZone, readAt),
        ),
  };

  const hrefById = new Map<string, string>();
  for (const item of siblingList) {
    const href = spaceFileHref(
      webBase,
      scene,
      spaceFileTargetPath(item, duplicates),
      item.version,
    );
    if (href) hrefById.set(item.id, href);
  }
  const fileRecords = siblingList.map((item) =>
    item.id === file.id
      ? record
      : siblingFileRecord(
          locale,
          item,
          hrefById.get(item.id) ?? "",
          timeZone,
          readAt,
        ),
  );

  const linkStatusDate = file.link?.status_at
    ? noticeDate(locale, file.link.status_at, timeZone, readAt)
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

  const downloadHref = spaceFileDownloadHref(
    webBase,
    scene,
    file.id,
    file.version,
  );

  return (
    <FileView
      namespace={scene.namespace}
      spaceId={scene.spaceId}
      spaceSlug={scene.spaceSlug}
      navigation={scene.navigation}
      webBase={webBase}
      phone={phone}
      panel={inPanel}
      headingLevel={inPanel && !phone ? 2 : 1}
      paneHeader={false}
      hideBack={inPanel}
      state="ready"
      address={{ record: file.id, version: file.version }}
      files={fileRecords}
      permissions={{}}
      link={linkCard}
      mayReportLink={false}
      showVersions={!file.link}
      canCompare={false}
      viewer={reader}
      allFilesHref={inPanel ? undefined : allFilesHref}
      tasksHref={inPanel ? undefined : tasksHref}
      onNavigate={(href) => {
        if (
          (inPanel || panelOpen) &&
          isSameSpacePanelHref(webBase, scene, href)
        ) {
          router.replace(href, { scroll: false });
        } else {
          router.push(href, { scroll: false });
        }
      }}
      onAddress={(next) => {
        if (next.record === file.id) {
          const target = record.versions.find(
            ({ number }) => number === next.version,
          )?.href;
          if (!target || next.version === file.version) return;
          if (inPanel) router.replace(target, { scroll: false });
          else window.location.assign(target);
          return;
        }
        const target = hrefById.get(next.record);
        if (!target) return;
        if (inPanel) router.replace(target, { scroll: false });
        else window.location.assign(target);
      }}
      onDialog={noop}
      onRetry={refresh}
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
