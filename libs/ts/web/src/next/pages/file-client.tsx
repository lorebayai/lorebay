"use client";

import { agentName } from "../../agent-name";
import { fileTombstoneText } from "@lorebay/ui/file-tombstone";
import { useLocale, useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { Banner } from "@lorebay/ui/banner";
import { History } from "lucide-react";
import { ErrorState } from "@lorebay/ui/error-state";
import { formats, useFormats } from "@lorebay/ui/format";
import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useEffect, useState } from "react";

import {
  fileVersionParam,
  type FileDetail,
  type FileVersion,
  type SpaceFileSummary,
} from "../../api/files";
import type { RecordPinState } from "../../server/record-pin-read";
import {
  sceneRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { useAppRefresh } from "../../shell/navigation";
import type {
  FileCopy,
  FileViewRecord,
} from "../../views/spaces/files/file-view/file-record";
import {
  FileView,
  type FileActionResult,
} from "../../views/spaces/files/file-view/file-view";
import type { LinkCardRecord } from "../../views/spaces/files/link-card/link-card-view";
import {
  fileBasename,
  fileKindLabel,
  fileVersionHref,
  isSameSpacePanelHref,
  linkAudienceText,
  spaceActor,
  spaceFileDownloadHref,
  spaceFileHref,
  spaceFilesHref,
  spaceFileRoleLabel,
} from "./files-data";
import { useSpacePanelKept } from "../layouts/space-panel";
import FileLoading from "./file-loading";
import FilePanelLoading from "./file-panel-loading";
import type { readFileView } from "../handlers/file-detail";
import { useFreshRead } from "./use-fresh-read";
import { usePhone } from "./use-phone";
import { useRecordPin, type RecordPinSpace } from "./use-record-pin";

type FileScene = {
  namespace: string;
  spaceId: string;
  spaceSlug: string;
  navigation: RouteNavigation;
};

const noop = () => {};
const refusedAction = (t: Translate): FileActionResult => ({
  kind: "refused",
  message: t("web.files.fileClient.unavailableAction"),
});

function fileActor(t: Translate, file: SpaceFileSummary, reader: string) {
  if (file.added_by) {
    const { name, former } = file.added_by;
    return { ...spaceActor(name), former, agent: false };
  }
  const name = file.agent_name ?? "";
  return {
    ...spaceActor(name),
    name: agentName(t, name, file.agent_sponsor, reader),
    harness: file.agent_vendor?.name,
  };
}

function siblingFileRecord(
  t: Translate,
  locale: string,
  sibling: SpaceFileSummary,
  href: string,
  timeZone: string,
  readAt: number,
  reader: string,
): FileViewRecord {
  return {
    id: sibling.id,
    href,
    title: sibling.title,
    filename: sibling.link
      ? (URL.parse(sibling.link.address)?.host ?? "")
      : fileBasename(sibling.name),
    kind: sibling.link
      ? t("web.files.fileClient.link")
      : fileKindLabel(t, sibling.kind),
    kindCode: sibling.link ? "link" : sibling.kind,
    role: spaceFileRoleLabel(t, sibling),
    scanReason:
      !sibling.link && sibling.scanned === false
        ? t("web.files.fileClient.notScannedReason", { brand: t("brand") })
        : undefined,
    description: sibling.summary,
    versions: [
      {
        number: sibling.version ?? 1,
        basis: 1,
        date: formats(locale, timeZone).date(sibling.created_at, readAt),
        size: sibling.link
          ? ""
          : sibling.size !== undefined
            ? formats(locale).size(sibling.size)
            : "",
        author: fileActor(t, sibling, reader),
      },
    ],
  };
}

function versionCopy(
  t: Translate,
  reader: string,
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
      tombstone: fileTombstoneText(
        t,
        version,
        { locale, now: readAt, timeZone },
        number,
      ),
      href: address,
    };
  }
  const { author } = version;
  return {
    number,
    basis: 1,
    date: formats(locale, timeZone).date(version.created_at, readAt),
    size: formats(locale).size(version.size),
    author:
      author.kind === "person"
        ? { ...spaceActor(author.name), former: author.former, agent: false }
        : {
            ...spaceActor(author.name),
            name: agentName(t, author.name, author.for, reader),
            harness: author.vendor?.name,
          },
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
  const t = useTranslations();
  const files = spaceFilesHref(webBase, scene);
  return (
    <ErrorState
      variant="generic"
      headingLevel={layout === "panel" ? 2 : 1}
      title={
        version
          ? t("web.files.fileClient.fileVersion", { version })
          : t("web.files.fileClient.fileUnavailable")
      }
      detail={[tombstone ?? t("web.files.fileClient.readError")]}
      back={
        files && (
          <Button render={<a href={files} />}>
            {t("web.files.fileClient.backToFiles")}
          </Button>
        )
      }
    />
  );
}

export function FileClient({
  path,
  filePath,
  fileId,
  version,
  notKept,
  ...props
}: {
  path: string;
  filePath: string;
  fileId?: string;
  version?: string;
  notKept?: string;
  scene: FileScene;
  webBase: string;
  namespaceId: string;
  reader: string;
  space: RecordPinSpace;
  pin?: RecordPinState;
  readAt: number;
  timeZone: string;
  layout: "page" | "panel";
}) {
  const t = useTranslations();
  const locale = useLocale();
  const currentPath = usePathname();
  const selector = fileVersionParam(useSearchParams());
  const [landed, setLanded] = useState<{ path: string; version: string }>();
  if (
    currentPath === path &&
    selector?.success &&
    notKept !== undefined &&
    selector.data === notKept
  ) {
    if (landed?.path !== path || landed.version !== notKept)
      setLanded({ path, version: notKept });
  } else if (
    landed &&
    (landed.path !== path ||
      currentPath !== path ||
      !selector?.success ||
      (selector.data !== undefined && selector.data !== landed.version))
  ) {
    setLanded(undefined);
  }
  const missing =
    notKept ?? (landed?.path === path ? landed.version : undefined);
  const { panelOpen } = useSpacePanelKept();
  const active =
    (props.layout === "page" && panelOpen) ||
    (currentPath === path &&
      selector?.success &&
      (selector.data === version ||
        (missing !== undefined && selector.data === missing)));
  const { scene, webBase, readAt } = props;
  const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/file-detail`);
  url.search = new URLSearchParams({
    namespace: scene.navigation.namespaceId ?? scene.namespace,
    space: scene.spaceId,
    file: fileId ?? filePath,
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
  const asked =
    (detail?.kind === "open" ? detail.notKept : undefined) ?? missing;
  useEffect(() => {
    if (
      !active ||
      currentPath !== path ||
      missing === undefined ||
      !selector?.success ||
      selector.data !== missing
    )
      return;
    // Next installs its history patch after child effects on a document load.
    const timer = window.setTimeout(() => {
      const address = new URL(window.location.href);
      if (
        address.pathname !== path ||
        address.searchParams.get("v") !== missing
      )
        return;
      address.searchParams.delete("v");
      // Next skips router updates when its own history state is passed back.
      window.history.replaceState(null, "", address.href);
    }, 0);
    return () => {
      window.clearTimeout(timer);
    };
  }, [active, currentPath, path, missing, selector?.success, selector?.data]);
  if (!active) return null;
  if (detail === undefined)
    return props.layout === "panel" ? <FilePanelLoading /> : <FileLoading />;
  if (!detail || detail.kind === "erased") {
    return (
      <FileUnavailable
        {...props}
        version={detail && "number" in detail ? String(detail.number) : version}
        tombstone={
          detail?.tombstone !== undefined
            ? fileTombstoneText(
                t,
                { ...detail, tombstone: detail.tombstone },
                {
                  locale,
                  now: props.readAt,
                  timeZone: props.timeZone,
                },
              )
            : undefined
        }
      />
    );
  }
  const matchedPin =
    fileId && detail.file.id === fileId ? props.pin : undefined;
  return (
    <FileDetailView
      {...props}
      pin={matchedPin}
      file={detail.file}
      siblings={detail.siblings}
      notKept={asked}
    />
  );
}

function FileDetailView({
  scene,
  webBase,
  namespaceId,
  reader,
  space,
  pin,
  file,
  siblings,
  readAt,
  timeZone,
  layout,
  notKept,
}: {
  scene: FileScene;
  webBase: string;
  namespaceId: string;
  reader: string;
  space: RecordPinSpace;
  pin?: RecordPinState;
  file: FileDetail;
  siblings?: readonly SpaceFileSummary[];
  readAt: number;
  timeZone: string;
  layout: "page" | "panel";
  notKept?: string;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const router = useRouter();
  const refresh = useAppRefresh();
  const recordPin = useRecordPin({
    namespaceId,
    spaceId: scene.spaceId,
    space,
    record: {
      id: file.id,
      objectName: file.title,
      version: file.link ? undefined : file.version,
    },
    pin,
  });
  const { panelOpen, reportActiveFile } = useSpacePanelKept();
  useEffect(() => {
    if (layout === "panel") {
      reportActiveFile({ id: file.id, title: file.title });
    }
  }, [file.id, file.title, layout, reportActiveFile]);
  const sidePanelPhone = useSidePanelPhone();
  const pagePhone = usePhone();
  const inPanel = layout === "panel";
  const phone = inPanel ? sidePanelPhone : pagePhone;

  const siblingList =
    siblings && siblings.some(({ id }) => id === file.id) ? siblings : [file];

  const filesHref = spaceFilesHref(webBase, scene);
  const allFilesHref = filesHref ? `${filesHref}?view=all` : undefined;
  const tasksHref = sceneRouteHref(webBase, scene, "tasks");
  const recordHref = spaceFileHref(webBase, scene, file.id) ?? "";
  const taskHref = file.task
    ? sceneRouteHref(webBase, scene, "task", file.task.key)
    : undefined;
  const created = formats(locale, timeZone).date(file.created_at, readAt);
  const actor = fileActor(t, file, reader);
  const selected = file.versions.find(({ number }) => number === file.version);
  const sponsor =
    selected && "author" in selected && selected.author.kind === "agent"
      ? selected.author.for
      : undefined;

  const record: FileViewRecord = {
    id: file.id,
    href: recordHref,
    title: file.title,
    filename: file.link
      ? (URL.parse(file.link.address)?.host ?? "")
      : fileBasename(file.name),
    kind: file.link
      ? t("web.files.fileClient.link")
      : fileKindLabel(t, file.kind),
    kindCode: file.link ? "link" : file.kind,
    role: spaceFileRoleLabel(t, file),
    scanReason:
      !file.link && file.scanned === false
        ? t("web.files.fileClient.notScannedReason", { brand: t("brand") })
        : undefined,
    task:
      file.task && taskHref
        ? {
            key: file.task.key,
            title: file.task.title,
            href: taskHref,
            sponsor: sponsor?.name,
            sponsorFormer: sponsor?.former,
          }
        : undefined,
    description: file.summary,
    text: file.link ? undefined : file.text,
    hiddenRuns: file.hidden_runs,
    textCut: file.text_cut,
    pins:
      !file.link &&
      recordPin.pin?.pinned &&
      recordPin.pin.by !== undefined &&
      recordPin.pin.version !== undefined
        ? [
            {
              version: recordPin.pin.version,
              place: space.name ?? "",
              by: recordPin.pin.by,
            },
          ]
        : undefined,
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
          versionCopy(t, reader, locale, version, recordHref, timeZone, readAt),
        ),
  };

  const hrefById = new Map<string, string>();
  for (const item of siblingList) {
    const href = spaceFileHref(webBase, scene, item.id, item.version);
    if (href) hrefById.set(item.id, href);
  }
  const fileRecords = siblingList.map((item) =>
    item.id === file.id
      ? record
      : siblingFileRecord(
          t,
          locale,
          item,
          hrefById.get(item.id) ?? "",
          timeZone,
          readAt,
          reader,
        ),
  );

  const linkStatusDate = file.link?.status_at
    ? formats(locale, timeZone).date(file.link.status_at, readAt)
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
        // The card's "for" line names the sponsor, so only it carries the mark.
        author: file.link.recorded_for_former
          ? { ...actor, name: file.agent_name ?? "" }
          : actor,
        sponsor: file.link.recorded_for_name,
        sponsorFormer: file.link.recorded_for_former,
        date: created,
        summary: file.summary ?? "",
        live: file.link.version === "live",
        versionLabel:
          file.link.version && file.link.version !== "live"
            ? file.link.version
            : undefined,
        status: file.link.status
          ? linkStatusDate
            ? t("web.files.fileClient.statusAsOf", {
                status: file.link.status,
                date: linkStatusDate,
              })
            : file.link.status
          : linkStatusDate
            ? t("web.files.fileClient.asOf", { date: linkStatusDate })
            : "",
        statusAge:
          file.link.status_at && linkStatusDays > 7
            ? t("web.files.fileClient.daysAgo", { count: linkStatusDays })
            : undefined,
        access: linkAudienceText(t, format, file.link.audience),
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
  const missingVersion = file.versions.find(
    ({ number }) => String(number) === notKept,
  );

  return (
    <>
      {notKept !== undefined && (
        <Banner
          tone="neutral"
          titleElement="span"
          icon={History}
          title={t("web.files.fileClient.versionNotKept", { asked: notKept })}
        >
          {missingVersion && "tombstone" in missingVersion && (
            <>
              {fileTombstoneText(
                t,
                missingVersion,
                { locale, now: readAt, timeZone },
                missingVersion.number,
              )}{" "}
            </>
          )}
          {t("web.files.fileClient.readingCurrent", {
            current: String(file.version),
          })}
        </Banner>
      )}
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
        namespaceId={namespaceId}
        viewer={reader}
        viewerId={reader}
        allFilesHref={inPanel ? undefined : allFilesHref}
        tasksHref={inPanel ? undefined : tasksHref}
        pinFor={(target) => {
          if (!recordPin.controls) return undefined;
          if (target.kind === "link") {
            return target.link.id === file.id ? recordPin.controls : undefined;
          }
          return target.file.id === file.id &&
            target.copy.number === file.version
            ? recordPin.controls
            : undefined;
        }}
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
        onAction={() => refusedAction(t)}
        onReportLink={() => refusedAction(t)}
      />
      {recordPin.toaster}
    </>
  );
}
