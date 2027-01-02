"use client";

import { agentName } from "../../agent-name";
import { RecentVisit } from "../../shell/recent-visits";
import { fileTombstoneText } from "@lorebay/ui/file-tombstone";
import { useLocale, useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { Banner } from "@lorebay/ui/banner";
import { History } from "lucide-react";
import { ErrorState } from "@lorebay/ui/error-state";
import {
  DeletedVersionAction,
  DeletedVersionView,
  deletedVersionSentence,
  nonBreakingDate,
} from "../../views/spaces/files/file-view/deleted-version-view";
import type { NewestLiveFile } from "../handlers/file-version";
import { formats, useFormats } from "@lorebay/ui/format";
import { useSidePanelClose, useSidePanelPhone } from "@lorebay/ui/side-panel";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import {
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import {
  fileSelection,
  type FileAttachment,
  type FileComparison,
  type FileDetail,
  type FileVersion,
  type LinkReport,
  type SpaceFileSummary,
} from "../../api/files";
import {
  plainViewerRendition,
  type PlainFilePreview,
} from "../../api/previews";
import type { RecordPinState } from "../../server/record-pin-read";
import { isReleased } from "../../capabilities";
import {
  basedRouteHref,
  sceneRouteHref,
  viewStateKey,
  type RouteNavigation,
  type SceneNavigation,
} from "../../shell/route-navigation";
import { useAppRefresh } from "../../shell/navigation";
import { useWebSettings } from "../../shell/web-settings";
import type {
  FileCopy,
  FileDeletePreviewState,
  FileViewRecord,
} from "../../views/spaces/files/file-view/file-record";
import { isComparableText } from "../../views/spaces/files/file-view/file-record";
import {
  FileView,
  type FileActionResult,
  type FileDialog,
} from "../../views/spaces/files/file-view/file-view";
import { DeletedFileComparison } from "../../views/spaces/files/file-view/file-comparison";
import { FileViewActivity } from "../../views/spaces/files/file-view/file-view-activity";
import type { LinkCardRecord } from "../../views/spaces/files/link-card/link-card-view";
import { canActInSpace } from "./task-projection";
import { previewsAsImage } from "../../views/spaces/tasks/task-page/files-model";
import {
  fileBasename,
  fileContentUrl,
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
import {
  deleteFileVersionAction,
  previewDeleteFileVersionAction,
  removeCheckFileAction,
  reportLinkAction,
  restoreFileVersionAction,
  withdrawLinkReportAction,
} from "../actions/file";
import {
  connectionMissingKey,
  isBrowserOffline,
  newIdempotencyKey,
  refusalText,
} from "../../shell/action-result";
import { FrameOfflineRetry } from "../../shell/offline-retry";
import type { readFileView } from "../handlers/file-detail";
import { useFreshRead } from "./use-fresh-read";
import { usePhone } from "./use-phone";
import { useRecordComments } from "./use-record-comments";
import { useRecordPin, type RecordPinSpace } from "./use-record-pin";
import { MarkdownSourceError, readMarkdownSource } from "./markdown-source";
import { renewStillOnce, usePreviewRenewals } from "./use-preview-renewals";

type FileScene = {
  namespace: string;
  spaceId: string;
  spaceSlug: string;
  navigation: RouteNavigation;
};

function watchConnection(update: () => void) {
  window.addEventListener("online", update);
  window.addEventListener("offline", update);
  return () => {
    window.removeEventListener("online", update);
    window.removeEventListener("offline", update);
  };
}

const initiallyOnline = () => false;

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

function attachmentParent(
  webBase: string,
  scene: SceneNavigation,
  { goal, entry, proposal }: FileAttachment,
): FileViewRecord["attachedTo"] {
  if (goal)
    return {
      kind: "check",
      title: goal.title,
      href: sceneRouteHref(webBase, scene, "goal", goal.key),
    };
  if (!entry) return;
  if (proposal)
    return {
      kind: "proposal",
      title: entry.name,
      href: sceneRouteHref(webBase, scene, "request", proposal.request_key),
    };
  return {
    kind: "entry",
    title: entry.name,
    href:
      scene.spaceSlug &&
      basedRouteHref(webBase, "knowledge", {
        namespace: scene.namespace,
        space: scene.spaceSlug,
        path: entry.path,
      }),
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
  previewSrc?: string,
  review?: {
    verdict?: FileCopy["verdict"];
    result?: number;
  },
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
    verdict: review?.verdict,
    result: review?.result,
    restoredFrom: version.restored_from_version,
    scanned: version.scanned,
    href: address,
    preview: previewSrc ? { kind: "image", src: previewSrc } : undefined,
  };
}

export function FileUnavailable({
  scene,
  webBase,
  layout,
  version,
  tombstone,
  tombstoneCode,
  tombstoneValues,
  newest,
  newestHref,
  timeZone,
  readAt,
  retry,
  onBack,
  backHref,
}: {
  scene: FileScene;
  webBase: string;
  layout: "page" | "panel";
  version?: string;
  tombstone?: string;
  tombstoneCode?: string;
  tombstoneValues?: Record<string, unknown>;
  newest?: NewestLiveFile;
  newestHref?: string;
  timeZone?: string;
  readAt?: number;
  retry?: () => void;
  onBack?: () => void;
  backHref?: string;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const sidePanelPhone = useSidePanelPhone();
  const closePanel = useSidePanelClose();
  const pagePhone = usePhone();
  const phone = layout === "panel" ? sidePanelPhone : pagePhone;
  const files = spaceFilesHref(webBase, scene);
  if (tombstone && version && !retry) {
    const newestDate =
      newest && timeZone && readAt !== undefined
        ? formats(locale, timeZone).date(newest.created_at, readAt)
        : undefined;
    const isDeleted = tombstoneCode === "file_gone.deleted";
    const by =
      typeof tombstoneValues?.by === "string" && tombstoneValues.by.length > 0
        ? tombstoneValues.by
        : undefined;
    const date =
      typeof tombstoneValues?.at === "string" &&
      !Number.isNaN(Date.parse(tombstoneValues.at)) &&
      timeZone &&
      readAt !== undefined
        ? formats(locale, timeZone).date(tombstoneValues.at, readAt)
        : undefined;
    const reason =
      typeof tombstoneValues?.reason === "string" &&
      tombstoneValues.reason.trim().length > 0
        ? tombstoneValues.reason.trim()
        : undefined;
    const useDeletedSentence = isDeleted && Boolean(by || reason || date);
    const title =
      tombstoneCode === "file_gone.removed"
        ? t("web.files.fileView.goneRemovedTitle")
        : tombstoneCode === "file_gone.erased"
          ? t("web.files.fileView.goneErasedTitle")
          : t("web.files.fileView.goneVersionTitle");
    const panelBack = layout === "panel" && phone ? closePanel : undefined;
    const resolvedOnBack = layout === "panel" ? panelBack : onBack;
    const resolvedBackHref = layout === "panel" ? undefined : backHref;
    const resolvedFileTitle =
      newest?.title ??
      (resolvedBackHref === files
        ? t("web.files.fileView.allFiles")
        : undefined);
    return (
      <DeletedVersionView
        fileTitle={resolvedFileTitle}
        filename={newest?.name ? fileBasename(newest.name) : undefined}
        version={version}
        title={title}
        phone={phone}
        headingLevel={layout === "panel" ? 2 : 1}
        onBack={resolvedOnBack}
        backHref={resolvedBackHref}
        line={
          useDeletedSentence
            ? deletedVersionSentence(t, { by, date, reason })
            : tombstone
        }
        action={
          newestHref && newest ? (
            <DeletedVersionAction
              phone={phone}
              href={newestHref}
              label={
                newestDate
                  ? t("web.files.fileView.goneOpenNewest", {
                      date: nonBreakingDate(newestDate),
                    })
                  : t("web.files.fileView.goneOpenNewestVersion", {
                      version: newest.number,
                    })
              }
            />
          ) : files ? (
            <DeletedVersionAction
              phone={phone}
              href={files}
              label={t("web.files.fileView.goneBackToFiles")}
            />
          ) : undefined
        }
      />
    );
  }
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
      home={
        retry && (
          <Button onClick={retry}>{t("web.files.fileView.tryAgain")}</Button>
        )
      }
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
  selection,
  ...props
}: {
  path: string;
  filePath: string;
  fileId?: string;
  selection: NonNullable<ReturnType<typeof fileSelection>>;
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
  const refresh = useAppRefresh();
  const refusedRead = useRef<string | undefined>(undefined);
  const { v, compare } = selection;
  const search = useSearchParams();
  const selector = fileSelection(search);
  const [cleared, setCleared] = useState(false);
  const [readRevision, setReadRevision] = useState(0);
  const retry = () => {
    setReadRevision((revision) => revision + 1);
  };
  const frameOffline = useContext(FrameOfflineRetry) !== null;
  const browserOffline = useSyncExternalStore(
    watchConnection,
    isBrowserOffline,
    initiallyOnline,
  );
  const offline = frameOffline || browserOffline;
  const { panelOpen } = useSpacePanelKept();
  const active =
    (props.layout === "page" && panelOpen) ||
    (currentPath === path &&
      selector &&
      ((selector.v === v && selector.compare === compare) ||
        (cleared &&
          selector.v === undefined &&
          selector.compare === undefined)));
  const { scene, webBase, readAt } = props;
  const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/file-detail`);
  url.search = new URLSearchParams({
    namespace: props.namespaceId,
    space: scene.spaceId,
    file: fileId ?? filePath,
    ...(!cleared && v && { v }),
    ...(!cleared && compare && { compare }),
  }).toString();
  const [missing, setMissing] = useState<{ value: string; pair: boolean }>();
  const readSeq = useRef(0);
  const attemptSeq = useRef(0);
  const markReportAttempt = () => {
    attemptSeq.current += 1;
  };
  const [refreshRevision, setRefreshRevision] = useState(0);
  const refreshScope = JSON.stringify([
    url.href,
    readRevision,
    readAt,
    refreshRevision,
  ]);
  const keepOnTransient = useRef<string | undefined>(undefined);
  const refreshInPlace = (reportCheck = false) => {
    const next = refreshRevision + 1;
    keepOnTransient.current = reportCheck
      ? JSON.stringify([url.href, readRevision, readAt, next])
      : undefined;
    setRefreshRevision(next);
  };
  const readResult = useFreshRead(
    active ? JSON.stringify([url.href, readRevision]) : undefined,
    JSON.stringify([readAt, refreshRevision]),
    async (signal) => {
      const startedForAttempt = attemptSeq.current;
      const data = await readFileDetail(url, signal).catch((error: unknown) => {
        if (
          !signal.aborted &&
          error instanceof FileReadError &&
          [401, 403, 404].includes(error.status) &&
          refusedRead.current !== url.href
        ) {
          refusedRead.current = url.href;
          refresh();
        }
        throw error;
      });
      if (!signal.aborted) refusedRead.current = undefined;
      return {
        data,
        seq: signal.aborted ? readSeq.current : ++readSeq.current,
        reportRead: startedForAttempt,
      };
    },
    (error) =>
      keepOnTransient.current === refreshScope && isTransientReadError(error),
  );
  const detail = readResult ? readResult.data : readResult;
  const detailSeq = readResult?.seq ?? 0;
  const reportRead = readResult?.reportRead ?? 0;
  const missingPair =
    detail && "missingPair" in detail ? detail.missingPair : undefined;
  const ignoredPair =
    detail && "ignoredPair" in detail ? detail.ignoredPair : undefined;
  const missingVersion = detail?.kind === "open" ? detail.notKept : undefined;
  const asked = missingPair ?? missingVersion;
  const discard = ignoredPair ?? asked;
  const discardPair = !!(ignoredPair ?? missingPair);
  useEffect(() => {
    if (!active || currentPath !== path || !discard) return;
    // Next installs its history patch after child effects on a document load.
    const timer = window.setTimeout(() => {
      const address = new URL(window.location.href);
      const current = fileSelection(address.searchParams);
      if (
        address.pathname !== path ||
        (discardPair ? current?.compare : current?.v) !== discard
      )
        return;
      if (asked) setMissing({ value: asked, pair: discardPair });
      setCleared(true);
      address.searchParams.delete("compare");
      address.searchParams.delete("v");
      // Next skips router updates when its own history state is passed back.
      window.history.replaceState(null, "", address.href);
    }, 0);
    return () => {
      window.clearTimeout(timer);
    };
  }, [active, currentPath, path, asked, discard, discardPair]);
  if (!active) return null;
  if (detail === undefined && !offline)
    return props.layout === "panel" ? <FilePanelLoading /> : <FileLoading />;
  if (detail?.kind === "erased-comparison") {
    const comparison = detail.comparison;
    return (
      <DeletedFileComparison
        headingLevel={props.layout === "panel" ? 2 : 1}
        href={spaceFileHref(webBase, scene, comparison.id)}
        sides={[comparison.from, comparison.to].map((side) => ({
          number: side.number,
          hiddenRuns: side.hidden_runs,
          tombstone:
            "tombstone" in side
              ? fileTombstoneText(
                  t,
                  side,
                  { locale, now: readAt, timeZone: props.timeZone },
                  side.number,
                )
              : undefined,
        }))}
      />
    );
  }
  if (!detail || detail.kind === "erased") {
    const newest = detail && "newest" in detail ? detail.newest : undefined;
    const targetFileId = fileId ?? newest?.id;
    const newestHref =
      newest && targetFileId
        ? fileVersionHref(
            spaceFileHref(webBase, scene, targetFileId) ?? "",
            newest.number,
          )
        : undefined;
    const tombstoneCode =
      detail && "tombstone_code" in detail ? detail.tombstone_code : undefined;
    const tombstoneValues =
      detail && "tombstone_values" in detail
        ? detail.tombstone_values
        : undefined;
    const rawVersion =
      detail && "number" in detail
        ? String(detail.number)
        : typeof tombstoneValues?.version === "number" &&
            Number.isInteger(tombstoneValues.version)
          ? String(tombstoneValues.version)
          : v;
    const backHref =
      props.layout === "page"
        ? ((newest && targetFileId
            ? spaceFileHref(webBase, scene, targetFileId)
            : undefined) ?? spaceFilesHref(webBase, scene))
        : undefined;
    return (
      <FileUnavailable
        {...props}
        version={rawVersion}
        newest={newest}
        newestHref={newestHref}
        tombstoneCode={tombstoneCode}
        tombstoneValues={tombstoneValues}
        timeZone={props.timeZone}
        readAt={readAt}
        retry={!detail ? retry : undefined}
        backHref={backHref}
        tombstone={
          detail
            ? fileTombstoneText(t, detail, {
                locale,
                now: readAt,
                timeZone: props.timeZone,
              })
            : offline
              ? t(connectionMissingKey)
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
      key={JSON.stringify([
        props.reader,
        props.namespaceId,
        scene.spaceId,
        detail.file.id,
      ])}
      pin={matchedPin}
      file={detail.file}
      previewsReleased={detail.previewsReleased}
      plainPreview={detail.plainPreview}
      siblings={detail.siblings}
      comparison={detail.comparison}
      restorable={detail.restorable}
      review={detail.review}
      offline={offline}
      reread={retry}
      refreshInPlace={refreshInPlace}
      detailSeq={detailSeq}
      reportRead={reportRead}
      markReportAttempt={markReportAttempt}
      missing={
        missing ?? (asked ? { value: asked, pair: !!missingPair } : undefined)
      }
    />
  );
}

class FileReadError extends Error {
  readonly status: number;

  constructor(status: number) {
    super("Couldn’t read this file.");
    this.status = status;
  }
}

function isTransientReadError(error: unknown) {
  return (
    !(error instanceof FileReadError) ||
    error.status === 408 ||
    error.status === 429 ||
    error.status >= 500
  );
}

async function readFileDetail(url: URL, signal?: AbortSignal) {
  const response = await fetch(url, { signal, cache: "no-store" });
  if (!response.ok) throw new FileReadError(response.status);
  return (await response.json()) as Awaited<ReturnType<typeof readFileView>>;
}

function FileDetailView({
  scene,
  webBase,
  namespaceId,
  reader,
  space,
  pin,
  file,
  previewsReleased,
  plainPreview,
  siblings,
  readAt,
  timeZone,
  layout,
  missing,
  comparison,
  restorable,
  review,
  offline,
  reread,
  refreshInPlace,
  detailSeq,
  reportRead,
  markReportAttempt,
}: {
  scene: FileScene;
  webBase: string;
  namespaceId: string;
  reader: string;
  space: RecordPinSpace;
  pin?: RecordPinState;
  file: FileDetail;
  previewsReleased: boolean;
  plainPreview?: PlainFilePreview;
  siblings?: readonly SpaceFileSummary[];
  readAt: number;
  timeZone: string;
  layout: "page" | "panel";
  missing?: { value: string; pair: boolean };
  comparison?: FileComparison;
  restorable: boolean;
  review?: Awaited<ReturnType<typeof readFileView>> extends infer T
    ? T extends { kind: "open"; review: infer R }
      ? R
      : undefined
    : never;
  offline: boolean;
  reread: () => void;
  refreshInPlace: (reportCheck?: boolean) => void;
  detailSeq: number;
  reportRead: number;
  markReportAttempt: () => void;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const router = useRouter();
  const refresh = useAppRefresh();
  const foreground = useContext(FileViewActivity);
  const { live } = useWebSettings();
  const token = plainPreview?.grant?.token;
  const rendition = plainViewerRendition(plainPreview);
  const activePreview = foreground && !offline;
  usePreviewRenewals({
    webBase,
    namespaceId,
    tokens: token ? [token] : [],
    intervalMs: live.previewRenewMs,
    enabled:
      activePreview && (rendition === "display" || rendition === "pages"),
    onRefused: () => {
      refreshInPlace();
    },
  });
  const imageRenewal = useRef<
    { controller: AbortController; result: Promise<boolean> } | undefined
  >(undefined);
  useEffect(
    () => () => {
      imageRenewal.current?.controller.abort();
      imageRenewal.current = undefined;
    },
    [activePreview, token],
  );

  function renewImage() {
    if (!activePreview || !token) return Promise.resolve(false);
    if (imageRenewal.current) return imageRenewal.current.result;
    const controller = new AbortController();
    const result = renewStillOnce(
      webBase,
      namespaceId,
      token,
      controller.signal,
    ).then((result) => {
      if (imageRenewal.current?.controller === controller)
        imageRenewal.current = undefined;
      if (controller.signal.aborted) return false;
      if (result === "refused") refreshInPlace();
      return result === "renewed";
    });
    imageRenewal.current = { controller, result };
    return result;
  }

  const markdown =
    plainPreview?.text?.form === "markdown" ? plainPreview.text : undefined;
  const version = file.version;
  const source =
    markdown && version !== undefined
      ? async (signal: AbortSignal) => {
          const url = fileContentUrl(
            { webBase, namespace: namespaceId, space: scene.spaceId },
            file.id,
            version,
          );
          try {
            return await readMarkdownSource(url, markdown.cut, signal);
          } catch (error) {
            if (!signal.aborted && error instanceof MarkdownSourceError) {
              if ([401, 403, 404].includes(error.status)) refresh();
              if ([401, 403, 404, 409].includes(error.status)) refreshInPlace();
            }
            throw error;
          }
        }
      : undefined;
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

  const commentsReleased = isReleased("comments", scene.navigation.released);
  // LinkCardView has no comments control.
  const commentsEnabled = commentsReleased && !file.link;
  const canPostComments =
    commentsEnabled &&
    canActInSpace(space) &&
    scene.navigation.permissions?.has("write_content") === true;
  const recordHref = spaceFileHref(webBase, scene, file.id) ?? "";
  const commentsRecord = useRecordComments({
    enabled: commentsEnabled,
    webBase,
    namespaceId,
    spaceId: scene.spaceId,
    space,
    viewerId: reader,
    recordKind: "file",
    recordRef: file.id,
    recordId: viewStateKey("file", namespaceId, scene.spaceId, file.id),
    recordLabel: t("web.files.fileView.commentRecordLabel", {
      title: `\u2068${file.title}\u2069`,
    }),
    recordHref,
    currentVersion: file.version,
    readAt,
    timeZone,
    offline,
    canWriteContent:
      scene.navigation.permissions?.has("write_content") === true,
  });

  const filesHref = spaceFilesHref(webBase, scene);
  const allFilesHref = filesHref;
  const tasksHref = sceneRouteHref(webBase, scene, "tasks");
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
  const reviewVerdict: FileCopy["verdict"] =
    review?.state === "done"
      ? review.waiting
        ? "to review"
        : review.review === "accepted"
          ? "accepted"
          : review.review === "declined"
            ? "declined"
            : review.review === "changes_requested"
              ? "returned"
              : undefined
      : undefined;
  const canReview = Boolean(
    review?.state === "done" &&
    review.waiting &&
    review.waitsOnId === reader &&
    !offline &&
    canActInSpace(space) &&
    taskHref,
  );
  const showImagePreview =
    !file.link && file.kind === "image" && previewsAsImage(file.name);
  const attachment = file.attached_to ?? undefined;
  const attachmentRemoved = Boolean(
    attachment && selected && "tombstone" in selected,
  );
  const mayRemove =
    attachment?.kind === "check" &&
    !attachmentRemoved &&
    canActInSpace(space) &&
    (attachment.attached_by.id === reader ||
      space.role === "owner" ||
      space.role === "admin");
  const mayDelete =
    !file.link &&
    !attachment &&
    (space.closed === "archived"
      ? space.role === "owner"
      : space.role === "owner" || space.role === "admin");

  const [dialog, setDialog] = useState<FileDialog>();
  const [deletePreviewEntry, setDeletePreviewEntry] = useState<{
    offerId: string;
    scopeKey: string;
    state: FileDeletePreviewState;
  }>();
  const [sentReports, setSentReports] = useState<{
    afterSeq: number;
    reports: readonly LinkReport[];
  }>();
  const detailSeqRef = useRef(detailSeq);
  useLayoutEffect(() => {
    detailSeqRef.current = detailSeq;
  }, [detailSeq]);
  const dialogId = useRef<string | undefined>(undefined);
  function changeDialog(next?: FileDialog, invalidate?: boolean) {
    dialogId.current = next?.offerId;
    setDialog(next);
    if (!next || next.action.kind !== "delete")
      setDeletePreviewEntry(undefined);
    if (invalidate) reread();
  }
  useEffect(
    () => () => {
      dialogId.current = undefined;
    },
    [],
  );
  function loadDeletePreview(targetVersion: number, offerId: string) {
    const scopeKey = viewStateKey(
      namespaceId,
      scene.spaceId,
      reader,
      file.id,
      targetVersion,
    );
    setDeletePreviewEntry({
      offerId,
      scopeKey,
      state: { status: "loading" },
    });
    void previewDeleteFileVersionAction({
      namespace: namespaceId,
      space: scene.spaceId,
      file: file.id,
      version: targetVersion,
      viewer: reader,
      idempotencyKey: newIdempotencyKey(),
    })
      .then((result) => {
        if (dialogId.current !== offerId) return;
        if (!result.ok) {
          setDeletePreviewEntry({
            offerId,
            scopeKey,
            state: {
              status: "error",
              message:
                refusalText(t, result) ??
                t("web.files.fileView.deletePreviewFailed"),
            },
          });
          return;
        }
        const { preview, confirmation } = result;
        setDeletePreviewEntry({
          offerId,
          scopeKey,
          state: {
            status: "ready",
            confirmation,
            preview: {
              number: preview.number,
              size: preview.size,
              createdAt: preview.created_at,
              checks: preview.checks.map((check) => ({
                id: check.id,
                goal: check.goal,
                check: check.check,
                goalTitle: check.goal_title,
                checkWording: check.check_wording,
              })),
              results: preview.results.map((entry) => ({
                taskId: entry.task_id,
                task: entry.task,
                taskTitle: entry.task_title,
                version: entry.version,
              })),
              pins: preview.pins.map((entry) => ({
                id: entry.id,
                place: entry.place,
                byId: entry.by_id,
                byName: entry.by_name,
                byFormer: entry.by_former,
              })),
            },
          },
        });
      })
      .catch(() => {
        if (dialogId.current !== offerId) return;
        setDeletePreviewEntry({
          offerId,
          scopeKey,
          state: {
            status: "error",
            message: t("web.files.fileView.deletePreviewFailed"),
          },
        });
      });
  }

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
            reviewHref: canReview ? taskHref : undefined,
          }
        : undefined,
    attached: Boolean(attachment),
    attachedTo: attachment && attachmentParent(webBase, scene, attachment),
    removed: attachmentRemoved,
    description: file.summary,
    text: file.link ? undefined : file.text,
    hiddenRuns: file.hidden_runs,
    textCut: file.text_cut,
    comparison: comparison && {
      difference: comparison.difference,
      unavailable: comparison.unavailable ?? undefined,
      largest:
        comparison.largest === null
          ? undefined
          : format.size(comparison.largest),
      sides: [comparison.from, comparison.to].map((side) => ({
        number: side.number,
        hiddenRuns: side.hidden_runs,
        download: side.download
          ? spaceFileDownloadHref(webBase, scene, file.id, side.number)
          : undefined,
      })),
    },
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
          versionCopy(
            t,
            reader,
            locale,
            version,
            recordHref,
            timeZone,
            readAt,
            showImagePreview && comparison && !("tombstone" in version)
              ? spaceFileDownloadHref(webBase, scene, file.id, version.number)
              : undefined,
            review && version.number === review.deliverableVersion
              ? { verdict: reviewVerdict, result: review.resultVersion }
              : undefined,
          ),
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

  const linkReports =
    sentReports && detailSeq === sentReports.afterSeq
      ? sentReports.reports
      : (file.link?.reports ?? []);
  const reportDates: string[] = [];
  const dayOfRead = format.isoDay(readAt);
  for (const entry of linkReports) {
    const day =
      format.isoDay(entry.reported_at) === dayOfRead
        ? t("web.files.linkCard.today")
        : format.monthDay(entry.reported_at);
    if (day && !reportDates.includes(day)) reportDates.push(day);
  }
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
        author:
          file.link.recorded_for_name && actor.agent
            ? { ...actor, name: actor.bareName ?? actor.name }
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
        status:
          file.link.status ||
          (linkStatusDate
            ? t("web.files.fileClient.asOf", { date: linkStatusDate })
            : ""),
        statusAge:
          file.link.status && linkStatusDays > 0
            ? t("web.files.fileClient.daysAgo", { count: linkStatusDays })
            : undefined,
        statusAt: file.link.status_at ?? undefined,
        statusExact: file.link.status_at
          ? format.dateTime(file.link.status_at, {
              dateStyle: "medium",
              timeStyle: "short",
            })
          : undefined,
        statusStale: linkStatusDays > 7,
        recordedAt: format.dateTime(file.created_at, {
          dateStyle: "medium",
          timeStyle: "short",
        }),
        access: linkAudienceText(t, format, file.link.audience),
        accessKind: file.link.audience?.kind,
        task:
          file.task && taskHref
            ? { title: file.task.title, key: file.task.key, href: taskHref }
            : { title: "", key: "", href: "" },
        sampleCopy: [],
        reporters: linkReports.map(({ person_id, name, former }) => ({
          id: person_id,
          name,
          former,
        })),
        reportedOn:
          reportDates.length > 0
            ? format.list(reportDates, "comma")
            : undefined,
      }
    : undefined;

  const missingVersion =
    !missing?.pair &&
    file.versions.find(({ number }) => String(number) === missing?.value);
  const mayRestore =
    restorable &&
    !space.closed &&
    (space.role === "owner" || space.role === "admin");
  const currentPair =
    comparison && ([comparison.from.number, comparison.to.number] as const);
  return (
    <>
      {missing && (
        <Banner
          tone="neutral"
          titleElement="span"
          icon={History}
          title={t(
            missing.pair
              ? "web.files.fileClient.pairNotKept"
              : "web.files.fileClient.versionNotKept",
            { asked: missing.value },
          )}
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
        state={offline ? "offline" : "ready"}
        address={{
          record: file.id,
          version: file.version,
          compare: currentPair,
        }}
        files={fileRecords}
        permissions={{
          remove: mayRemove,
          restore: mayRestore,
          delete: mayDelete,
          review: canReview,
          comment: commentsEnabled,
          postComment: canPostComments,
        }}
        spaceName={space.name ?? undefined}
        deletePreview={
          dialog?.action.kind === "delete" &&
          deletePreviewEntry?.offerId === dialog.offerId
            ? deletePreviewEntry.state
            : undefined
        }
        onPreviewDelete={(_file, targetVersion, offerId) => {
          loadDeletePreview(targetVersion, offerId);
        }}
        fileComments={
          commentsRecord
            ? { fileId: file.id, record: commentsRecord }
            : undefined
        }
        link={linkCard}
        mayReportLink={Boolean(file.link) && !space.closed}
        showVersions={!file.link}
        canCompare={isComparableText(file.kind) || showImagePreview}
        plainPreview={previewsReleased ? plainPreview : undefined}
        plainPreviewActions={{ source, renew: token ? renewImage : undefined }}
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
            router.push(href);
          }
        }}
        onAddress={(next) => {
          changeDialog();
          if (next.record === file.id) {
            const target = new URL(recordHref, webBase);
            if (next.compare)
              target.searchParams.set("compare", next.compare.join(".."));
            else if (next.version !== undefined)
              target.searchParams.set("v", String(next.version));
            if (target.href === window.location.href) return;
            if (inPanel) router.replace(target.href, { scroll: false });
            else router.push(target.href, { scroll: false });
            return;
          }
          const target = hrefById.get(next.record);
          if (!target) return;
          if (inPanel) router.replace(target, { scroll: false });
          else window.location.assign(target);
        }}
        dialog={dialog}
        onDialog={changeDialog}
        onRetry={refresh}
        onBack={() => {
          if (comparison) router.push(recordHref, { scroll: false });
          else router.back();
        }}
        downloadHref={
          file.link
            ? undefined
            : (record, copy) =>
                spaceFileDownloadHref(webBase, scene, record.id, copy.number)
        }
        onDownload={
          file.link
            ? undefined
            : (_file, copy) => {
                window.location.assign(
                  spaceFileDownloadHref(webBase, scene, file.id, copy.number),
                );
              }
        }
        onAction={async (_file, action, words, subject) => {
          const allowed =
            (action.kind === "remove" && mayRemove) ||
            (action.kind === "restore" &&
              mayRestore &&
              subject.version === action.version) ||
            (action.kind === "delete" &&
              mayDelete &&
              subject.version === action.version);
          if (
            !allowed ||
            offline ||
            isBrowserOffline() ||
            !dialog ||
            subject.recordId !== file.id ||
            subject.namespaceId !== namespaceId ||
            subject.spaceId !== scene.spaceId ||
            subject.viewerId !== reader
          )
            return refusedAction(t);
          const { offerId } = dialog;
          const address = window.location.href;
          function showLatest(version?: number) {
            if (
              dialogId.current !== offerId ||
              window.location.href !== address
            )
              return;
            changeDialog();
            const target = fileVersionHref(recordHref, version);
            if (new URL(target, webBase).href === address) refresh();
            else router.replace(target, { scroll: false });
          }
          if (action.kind === "delete") {
            const trimmed = words.trim();
            if (!trimmed)
              return {
                kind: "refused",
                message: t("web.files.fileView.deleteReasonRequired"),
              };
            const currentPreview =
              deletePreviewEntry?.offerId === offerId &&
              deletePreviewEntry.state.status === "ready"
                ? deletePreviewEntry.state
                : undefined;
            if (!currentPreview?.confirmation) {
              loadDeletePreview(action.version, offerId);
              return {
                kind: "refused",
                message: t("web.files.fileView.deletePreviewFailed"),
              };
            }
            const deletion = await deleteFileVersionAction({
              namespace: namespaceId,
              space: scene.spaceId,
              file: file.id,
              version: action.version,
              reason: trimmed,
              confirmation: currentPreview.confirmation,
              viewer: reader,
              idempotencyKey: newIdempotencyKey(),
            }).catch(() => undefined);
            if (deletion?.ok) {
              if (
                dialogId.current === offerId &&
                window.location.href === address
              ) {
                changeDialog();
                refreshInPlace();
                refresh();
              }
              return;
            }
            if (deletion && "preview" in deletion) {
              if (dialogId.current === offerId) {
                const { preview, confirmation } = deletion;
                setDeletePreviewEntry({
                  offerId,
                  scopeKey: deletePreviewEntry?.scopeKey ?? "",
                  state: {
                    status: "ready",
                    confirmation,
                    changed: true,
                    preview: {
                      number: preview.number,
                      size: preview.size,
                      createdAt: preview.created_at,
                      checks: preview.checks.map((check) => ({
                        id: check.id,
                        goal: check.goal,
                        check: check.check,
                        goalTitle: check.goal_title,
                        checkWording: check.check_wording,
                      })),
                      results: preview.results.map((entry) => ({
                        taskId: entry.task_id,
                        task: entry.task,
                        taskTitle: entry.task_title,
                        version: entry.version,
                      })),
                      pins: preview.pins.map((entry) => ({
                        id: entry.id,
                        place: entry.place,
                        byId: entry.by_id,
                        byName: entry.by_name,
                        byFormer: entry.by_former,
                      })),
                    },
                  },
                });
              }
              return {
                kind: "refused",
                message: t("web.files.fileView.deletePreviewChanged"),
              };
            }
            if (
              !deletion ||
              deletion.code === "unavailable" ||
              deletion.code === "idempotency.in_progress"
            )
              return {
                kind: "unknown",
                message: t("web.files.fileView.deleteUnanswered"),
              };
            if (deletion.code === "file.version_deleted") refreshInPlace();
            return {
              kind: "refused",
              message:
                refusalText(t, deletion) ??
                t("web.files.fileClient.unavailableAction"),
            };
          }
          if (action.kind === "remove") {
            const removal = await removeCheckFileAction({
              namespace: namespaceId,
              space: scene.spaceId,
              file: file.id,
              confirm: true,
              viewer: reader,
              idempotencyKey: newIdempotencyKey(),
            }).catch(() => undefined);
            if (removal?.ok) {
              if (
                dialogId.current === offerId &&
                window.location.href === address
              ) {
                changeDialog();
                refresh();
              }
              return;
            }
            if (
              !removal ||
              removal.code === "unavailable" ||
              removal.code === "idempotency.in_progress"
            )
              return {
                kind: "unknown",
                message: t("web.files.fileView.removeUnanswered"),
              };
            return {
              kind: "refused",
              message:
                refusalText(t, removal) ??
                t("web.files.fileClient.unavailableAction"),
            };
          }
          const result = await restoreFileVersionAction({
            namespace: namespaceId,
            space: scene.spaceId,
            file: file.id,
            viewer: reader,
            version: subject.version,
            idempotencyKey: newIdempotencyKey(),
          }).catch(() => undefined);
          if (result?.ok) {
            showLatest();
            return;
          }
          if (
            !result ||
            result.code === "unavailable" ||
            result.code === "idempotency.in_progress"
          ) {
            const message = t("web.files.fileView.restoreUnanswered");
            async function check(): Promise<FileActionResult> {
              const url = new URL(
                `${webBase.replace(/\/+$/u, "")}/web/file-detail`,
              );
              url.search = new URLSearchParams({
                namespace: namespaceId,
                space: scene.spaceId,
                file: file.id,
              }).toString();
              const detail = await readFileDetail(url).catch(() => undefined);
              if (!detail)
                return {
                  kind: "failed",
                  message: t("web.files.fileView.restoreReadFailed"),
                  check,
                };
              if (detail.kind !== "open") {
                showLatest();
                return;
              }
              const previous = file.versions[0]?.number ?? 0;
              const restored = detail.file.versions.find(
                (entry) =>
                  entry.number > previous &&
                  "restored_from_version" in entry &&
                  entry.restored_from_version === subject.version,
              );
              if (restored) {
                showLatest(
                  restored.number === detail.file.version
                    ? undefined
                    : restored.number,
                );
                return;
              }
              const source = detail.file.versions.find(
                ({ number }) => number === subject.version,
              );
              return {
                kind: "unknown",
                message,
                blocked: !detail.restorable || !source || "tombstone" in source,
              };
            }
            return { kind: "unknown", message, check };
          }
          const parts = [
            refusalText(t, result) ??
              t("web.files.fileClient.unavailableAction"),
            "suggestion" in result ? result.suggestion : undefined,
          ];
          return {
            kind: "refused",
            message: parts.filter(Boolean).join(" "),
            blocked:
              result.code === "file.version_deleted" ||
              result.code === "task.state_invalid",
            limit:
              "limit" in result && result.limit
                ? { ...result.limit, figure: format.size(result.limit.stop) }
                : undefined,
          };
        }}
        onReportLink={async (reported, subject) => {
          if (
            !file.link ||
            space.closed ||
            offline ||
            isBrowserOffline() ||
            subject.recordId !== file.id ||
            subject.namespaceId !== namespaceId ||
            subject.spaceId !== scene.spaceId ||
            subject.viewerId !== reader ||
            subject.version !== 1
          )
            return refusedAction(t);
          const send = reported ? reportLinkAction : withdrawLinkReportAction;
          const result = await send({
            namespace: namespaceId,
            space: scene.spaceId,
            file: file.id,
            viewer: reader,
            idempotencyKey: newIdempotencyKey(),
          }).catch(() => undefined);
          if (result?.ok) {
            setSentReports({
              afterSeq: detailSeqRef.current,
              reports: result.value.link.reports,
            });
            refreshInPlace();
            return;
          }
          if (
            !result ||
            result.code === "unavailable" ||
            result.code === "idempotency.in_progress"
          ) {
            markReportAttempt();
            return {
              kind: "unknown",
              message: t("web.files.fileView.restoreUnanswered"),
            };
          }
          return {
            kind: "refused",
            message:
              refusalText(t, result) ??
              t("web.files.fileClient.unavailableAction"),
          };
        }}
        reportRead={reportRead}
        onCheckReportLink={() => {
          refreshInPlace(true);
        }}
      />
      <RecentVisit kind="file" id={file.id} spaceId={scene.spaceId} />
      {recordPin.toaster}
    </>
  );
}
