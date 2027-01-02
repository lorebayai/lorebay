"use client";

import { useTranslations } from "#translator";
import { isReleased } from "../../../../capabilities";
import {
  FrameWebBase,
  PhoneWorkspaceFooter,
} from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  allowedSourceHref,
  followRouteLink,
  routeIsVisible,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { copyText } from "../../../../shell/copy-text";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { ImpactSummary, type ImpactFigure } from "@lorebay/ui/change-summary";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Input } from "@lorebay/ui/input";
import { GonePage } from "@lorebay/ui/tombstone";
import {
  ImageCompare,
  splitDifference,
  type ImageCompareProps,
} from "@lorebay/ui/diff-view";
import {
  ConfirmDialogPresence,
  type ConfirmationPresence,
} from "../../../../shell/confirm-dialog-presence";
import { personLabel } from "@lorebay/ui/person-label";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import { FoldRow } from "@lorebay/ui/fold-row";
import { useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { LimitLine } from "@lorebay/ui/limit-line";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, OutcomeRefresh } from "@lorebay/ui/outcome-line";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import {
  PinMenuItems,
  PinMoreSheet,
  type RecordPinControls,
  readerPin,
} from "@lorebay/ui/pin-button";
import { SidePanel, useSidePanelClose } from "@lorebay/ui/side-panel";
import { Paper } from "@lorebay/ui/result-reader";
import { ScanNotice } from "@lorebay/ui/scan-notice";
import {
  Agent,
  AgentName,
  Dock,
  Dot,
  Face,
  Modal,
  RowGroup,
  SpacePageLoading,
} from "@lorebay/ui/space-list";
import {
  CommentsPanel,
  commentCount,
  commentLauncher,
  type RecordComments,
} from "../../comments/comments-panel";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { usePinUndoOrigin } from "../../../../shell/pin-undo";
import { PageListState, OfflineNotice } from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import {
  ArrowLeft,
  Download,
  Ellipsis,
  GitCompareArrows,
  History,
  MessageSquare,
  File as FileIcon,
  FileX2,
  LoaderCircle,
  Presentation,
} from "lucide-react";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
  type SyntheticEvent,
} from "react";
import { ChecksTab } from "../../goals/goal-page/checks-tab";
import type { GoalCheck } from "../../goals/goal-page/goal-model";
import { keepTogether } from "../../space-words";
import { LinkCardView, type LinkCardRecord } from "../link-card/link-card-view";
import {
  FileOperations,
  FileViewActivity,
  useFileOperations,
  type FileActionResult,
} from "./file-view-activity";
export type { FileActionResult } from "./file-view-activity";
import type {
  FileAction,
  FileActor,
  FileAddress,
  FileCopy,
  FileDeletePreviewState,
  FilePermissions,
  FileViewRecord,
} from "./file-record";
import { SheetAgentMark, SheetFacts, StagedSheet } from "../staged-sheet";
import sheetCss from "../staged-sheet.module.css";
import {
  plainViewerRendition,
  type PlainFilePreview,
} from "../../../../api/previews";
import {
  fileExtension,
  formatDurationMs,
  previewKindIcon,
} from "../../../../file-kind";
import {
  PlainPreviewViewer,
  plainPreviewState,
  type PlainPreviewActions,
} from "./plain-file-preview";
import css from "./file-view.module.css";
import {
  DeletedFileComparison,
  FileComparisonContent,
  FileComparisonControls,
} from "./file-comparison";

import { fileRoutes, fileSource, tombstoneText } from "./file-record";
import { fileStateLabel, workState } from "./work-state";
import { LtrValue } from "@lorebay/ui/ltr-value";
import { canShareFile, shareFile, shareType } from "./file-share";

export interface FileViewProps extends SceneNavigation {
  phone: boolean;
  panel?: boolean;
  headingLevel?: 1 | 2;
  paneHeader?: boolean;
  hideBack?: boolean;
  state?:
    | "ready"
    | "loading"
    | "offline"
    | "offline-empty"
    | "error"
    | "unknown"
    | "no-access";
  blockedReason?: string;
  readOnlyNotice?: ReactNode;
  spaceBanner?: ReactNode;
  address: FileAddress;
  files: readonly FileViewRecord[];
  permissions: FilePermissions;
  link?: LinkCardRecord;
  mayReportLink?: boolean;
  showVersions?: boolean;
  canCompare?: boolean;
  viewer: string;
  viewerId: string;
  namespaceId: string;
  allFilesHref?: string;
  tasksHref?: string;
  origin?: { label: string; onBack: () => void };
  hiddenInitially?: boolean;
  dialog?: FileDialog;
  fileComments?: { fileId: string; record: RecordComments };
  receipt?: string;
  onNavigate?: (href: string) => void;
  onAddress: (address: FileAddress, source?: "keyboard") => void;
  onDialog: (dialog?: FileDialog, reread?: boolean) => void;
  onRetry: () => void;
  onBack: () => void;
  downloadHref?: (file: FileViewRecord, copy: FileCopy) => string;
  onDownload?: (file: FileViewRecord, copy: FileCopy) => void;
  copyHref?: string;
  onAction: (
    file: FileViewRecord,
    action: FileAction,
    words: string,
    subject: FileActionSubject,
  ) => FileActionResult | Promise<FileActionResult>;

  pinFor?: (
    target:
      | { kind: "file"; file: FileViewRecord; copy: FileCopy }
      | { kind: "link"; link: LinkCardRecord },
  ) => RecordPinControls | undefined;
  onReportLink: (
    reported: boolean,
    subject: FileActionSubject,
  ) => FileActionResult | Promise<FileActionResult>;
  reportRead?: number;
  onCheckReportLink?: () => void;
  onPreviewReady?: (file: FileViewRecord) => void;
  plainPreview?: PlainFilePreview;
  plainPreviewActions?: PlainPreviewActions;
  spaceName?: string;
  deletePreview?: FileDeletePreviewState;
  onPreviewDelete?: (
    file: FileViewRecord,
    version: number,
    offerId: string,
  ) => void;
}

export type FileActionSubject = Readonly<{
  namespace: string;
  namespaceId?: string;
  spaceId: string;
  recordId: string;
  version: number;
  viewerId?: string;
}>;

export type FileDialog = Readonly<{
  offerId: string;
  action: FileAction;
  selectedVersion: number;
  subject: FileActionSubject;
}>;

const compareColumnMinWidth = 880;
const subscribeToShareCapability = () => () => {};
const serverCannotShare = () => false;

function repeatsFileAction(kind: FileAction["kind"] | undefined) {
  return kind === "correct" || kind === "delete";
}

const verdictLowerKeys = {
  "to review": "web.files.fileView.verdictLowerToReview",
  delivered: "web.files.fileView.verdictLowerDelivered",
  returned: "web.files.fileView.verdictLowerReturned",
  accepted: "web.files.fileView.verdictLowerAccepted",
  declined: "web.files.fileView.verdictLowerDeclined",
} as const;

const parentLabelKeys = {
  check: "web.files.fileView.factGoal",
  entry: "web.files.fileView.factEntry",
  proposal: "web.files.fileView.factProposal",
} as const;

function backingChecks(file: FileViewRecord, copy?: FileCopy) {
  if (!copy || copy.restoredFrom !== undefined) return undefined;
  const ids = copy.checkIds;
  if (ids === undefined) return file.attached ? file.checks : undefined;
  return file.checks?.filter(({ id }) => ids.includes(id));
}

function Person({ name, former }: { name: string; former?: boolean }) {
  const t = useTranslations();
  return (
    <span className={css.identity}>
      <Face size="sm" name={name} />
      <span>{personLabel(t, { name, former })}</span>
    </span>
  );
}

function Author({ actor }: { actor: FileActor }) {
  return actor.agent || actor.harness ? (
    <Agent {...actor} small label />
  ) : (
    <Person name={actor.name} former={actor.former} />
  );
}

function Picture({
  picture,
  label,
}: {
  picture: NonNullable<FileCopy["picture"]>;
  label: string;
}) {
  if (picture.letter) {
    return (
      <div className={css.logoStage}>
        <div className={css.logoImage} role="img" aria-label={label}>
          <span aria-hidden="true">{picture.letter}</span>
        </div>
      </div>
    );
  }
  return (
    <div className={css.artwork} role="img" aria-label={label}>
      <div aria-hidden="true">
        <strong>{picture.name}</strong>
        <p>{picture.title}</p>
        <span>{keepTogether(picture.detail)}</span>
      </div>
    </div>
  );
}

function Evidence({
  title,
  checks,
  phone,
  proofHref,
  fileFinding,
}: {
  title: string;
  checks: readonly GoalCheck[];
  phone: boolean;
  proofHref: (check: GoalCheck) => string | undefined;
  fileFinding?: boolean;
}) {
  const [open, setOpen] = useState<string>();
  return (
    <section aria-label={title}>
      <ChecksTab
        checks={checks.map((check) => ({
          ...check,
          proof: undefined,
          target: undefined,
          attachments: undefined,
        }))}
        openCheck={open}
        onOpenCheck={setOpen}
        evidenceHref={(check) => {
          const original = checks.find(({ id }) => id === check.id);
          return original && proofHref(original);
        }}
        appearance={fileFinding ? "file" : undefined}
        phone={phone}
      />
    </section>
  );
}

function DeleteVersionDialog({
  file,
  version,
  phone,
  spaceName,
  previewState,
  onRetryPreview,
  onClose,
  onSubmit,
  pending,
  outcome,
  presence,
  restoreFocus,
}: {
  file: FileViewRecord;
  version: number;
  phone: boolean;
  spaceName?: string;
  previewState: FileDeletePreviewState;
  onRetryPreview?: () => void;
  onClose: () => void;
  onSubmit: (words: string) => void;
  pending: boolean;
  outcome?: FileActionResult;
  presence: ConfirmationPresence;
  restoreFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const format = useFormats();
  const inputId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const [words, setWords] = useState("");
  const [reasonError, setReasonError] = useState(false);

  const liveVersions = file.versions.filter(
    (entry) => !entry.deleted && !entry.tombstone,
  );
  const targetRecord = file.versions.find((entry) => entry.number === version);
  const targetIndex = liveVersions.findIndex(
    (entry) => entry.number === version,
  );
  const newestLive = liveVersions[0];
  const previousLive =
    targetIndex >= 0 ? liveVersions[targetIndex + 1] : undefined;
  const targetDate = targetRecord?.date || undefined;
  const timelineSteps = [
    ...(previousLive
      ? [
          {
            key: `prev-${String(previousLive.number)}`,
            date:
              previousLive.date ||
              t("web.files.fileView.fileVersion", {
                version: previousLive.number,
              }),
            state: t("web.files.fileView.deleteTimelineStays"),
            gone: false,
          },
        ]
      : []),
    {
      key: `target-${String(version)}`,
      date:
        targetDate ||
        t("web.files.fileView.fileVersion", {
          version,
        }),
      state: t("web.files.fileView.deleteTimelineGone"),
      gone: true,
    },
    ...(newestLive && newestLive.number !== version
      ? [
          {
            key: `newest-${String(newestLive.number)}`,
            date: t("web.files.fileView.deleteTimelineNewest"),
            state: t("web.files.fileView.deleteTimelineStays"),
            gone: false,
          },
        ]
      : []),
  ];

  const figures: ImpactFigure[] = [];
  if (previewState.status === "ready") {
    const { checks, results, pins } = previewState.preview;
    if (checks.length > 0) {
      figures.push({
        id: "checks",
        count: checks.length,
        label: t("web.files.fileView.deleteChecksCount", {
          count: checks.length,
        }),
        rows: checks.map((check) => ({
          id: check.id,
          label: check.goalTitle ?? t("web.files.fileView.deleteAffectedCheck"),
          detail: check.checkWording,
        })),
      });
    }
    if (results.length > 0) {
      figures.push({
        id: "results",
        count: results.length,
        label: t("web.files.fileView.deleteResultsCount", {
          count: results.length,
        }),
        rows: results.map((result) => ({
          id: `${result.taskId}-${String(result.version)}`,
          label:
            result.taskTitle ?? t("web.files.fileView.deleteAffectedResult"),
          detail: t("web.files.fileView.deleteResultVersion", {
            version: result.version,
          }),
        })),
      });
    }
    if (pins.length > 0) {
      figures.push({
        id: "pins",
        count: pins.length,
        label: t("web.files.fileView.deletePinsCount", {
          count: pins.length,
        }),
        rows: pins.map((pin) => ({
          id: pin.id,
          label: spaceName ?? t("web.files.fileView.deletePinnedInSpace"),
          detail: pin.byName
            ? t("web.files.fileView.deletePinnedBy", {
                by: personLabel(t, {
                  name: pin.byName,
                  former: pin.byFormer,
                }),
              })
            : undefined,
        })),
      });
    }
  }

  function attemptSubmit() {
    if (pending || previewState.status !== "ready") return;
    const trimmed = words.trim();
    if (!trimmed) {
      setReasonError(true);
      inputRef.current?.focus();
      return;
    }
    setReasonError(false);
    onSubmit(trimmed);
  }

  const noticeOutcome =
    outcome ??
    (previewState.status === "ready" && previewState.changed
      ? {
          kind: "refused" as const,
          message: t("web.files.fileView.deletePreviewChanged"),
        }
      : undefined);

  const detailFacts: Fact[] = [
    { label: t("web.files.fileView.deleteFactFile"), value: file.filename },
    {
      label: t("web.files.fileView.deleteFactVersion"),
      value: String(version),
    },
    ...(targetRecord?.size
      ? [
          {
            label: t("web.files.fileView.deleteFactSize"),
            value: targetRecord.size,
          },
        ]
      : previewState.status === "ready"
        ? [
            {
              label: t("web.files.fileView.deleteFactSize"),
              value: format.size(previewState.preview.size),
            },
          ]
        : []),
    ...(targetDate
      ? [
          {
            label: t("web.files.fileView.deleteFactCreated"),
            value: targetDate,
          },
        ]
      : []),
  ];

  return (
    <ConfirmDialog
      {...presence}
      presentation={phone ? "sheet" : "dialog"}
      layout="impact"
      tone="danger"
      title={
        targetDate
          ? t("web.files.fileView.deleteVersionTitle", {
              file: file.title,
              date: targetDate,
            })
          : t("web.files.fileView.deleteTitle", { version })
      }
      finalFocus={restoreFocus}
      confirmLabel={t("web.files.fileView.deleteConfirm")}
      cancelLabel={t("web.files.fileView.deleteCancel")}
      keepOnOutsidePress={words.length > 0}
      confirmLoading={pending}
      confirmDisabled={pending || previewState.status !== "ready"}
      notice={
        noticeOutcome ? <OutcomeLine outcome={noticeOutcome} /> : undefined
      }
      consequences={
        <div className={css.deleteFacts}>
          <div
            className={css.deleteTimeline}
            data-count={String(timelineSteps.length)}
          >
            {timelineSteps.map((step) => (
              <div
                key={step.key}
                className={css.deleteTimelineStep}
                data-gone={step.gone || undefined}
              >
                <span className={css.deleteTimelineDate}>{step.date}</span>
                <span className={css.deleteTimelineState}>{step.state}</span>
              </div>
            ))}
          </div>
          {previewState.status === "loading" && (
            <p className={css.deletePreviewLoading} role="status">
              {t("web.files.fileView.deleteLoading")}
            </p>
          )}
          {previewState.status === "error" && (
            <div className={css.deletePreviewError} role="alert">
              <span>{previewState.message}</span>
              {onRetryPreview && (
                <Button size="sm" variant="secondary" onClick={onRetryPreview}>
                  {t("web.files.fileView.tryAgain")}
                </Button>
              )}
            </div>
          )}
          {figures.length > 0 && <ImpactSummary figures={figures} />}
          <div className={css.deleteDetails}>
            <Disclosure>
              <DisclosureTrigger variant="detail">
                {t("web.files.fileView.deleteSeeDetails")}
              </DisclosureTrigger>
              <DisclosurePanel>
                <FactList variant="detail" facts={detailFacts} />
              </DisclosurePanel>
            </Disclosure>
          </div>
          <form
            noValidate
            className={css.deleteReasonField}
            onSubmit={(event) => {
              event.preventDefault();
              attemptSubmit();
            }}
          >
            <label htmlFor={inputId} className={css.deleteReasonLabel}>
              {t("web.files.fileView.reasonLabel")}
            </label>
            <Input
              ref={inputRef}
              id={inputId}
              aria-required
              aria-invalid={reasonError || undefined}
              value={words}
              onChange={(event) => {
                setWords(event.target.value);
                if (reasonError && event.target.value.trim()) {
                  setReasonError(false);
                }
              }}
            />
            {reasonError && (
              <p className={css.deleteReasonError} role="alert">
                {t("web.files.fileView.deleteReasonRequired")}
              </p>
            )}
          </form>
        </div>
      }
      onConfirm={() => {
        attemptSubmit();
      }}
      onOpenChange={(open, details) => {
        if (open) return;
        if (details.returnValue === "confirm") details.cancel();
        else if (!pending) onClose();
      }}
    />
  );
}

function Confirmation({
  dialog,
  file,
  copy,
  phone,
  spaceName,
  deletePreview,
  onRetryPreview,
  onClose,
  onSubmit,
  onRestore,
  onNavigate,
  taskHref,
  pending,
  outcome: actionOutcome,
  presence,
  restoreFocus,
}: {
  dialog: FileAction;
  file: FileViewRecord;
  copy: FileCopy;
  phone: boolean;
  spaceName?: string;
  deletePreview?: FileDeletePreviewState;
  onRetryPreview?: () => void;
  onClose: (reread?: boolean) => void;
  onSubmit: (words: string) => void;
  onRestore: () => FileActionResult | Promise<FileActionResult>;
  onNavigate?: (href: string) => void;
  taskHref?: string;
  pending: boolean;
  outcome?: FileActionResult;
  presence: ConfirmationPresence;
  restoreFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const input = useId();
  const [words, setWords] = useState("");
  const [restoreOutcome, setRestoreOutcome] = useState<FileActionResult>();
  const sending = useRef(false);
  const outcome = dialog.kind === "restore" ? restoreOutcome : actionOutcome;
  const retryRead = restoreOutcome?.check;
  async function restore(send: typeof onRestore) {
    if (sending.current) return;
    sending.current = true;
    setRestoreOutcome({ kind: "pending" });
    try {
      const result = await send();
      if (result?.kind === "unknown" && result.check) {
        setRestoreOutcome({ kind: "pending", message: result.message });
        setRestoreOutcome(await result.check());
      } else setRestoreOutcome(result);
    } catch {
      setRestoreOutcome({ kind: "unknown", blocked: true });
    } finally {
      sending.current = false;
    }
  }

  const size = phone ? "touch" : "lg";

  if (dialog.kind === "chapter" || dialog.kind === "correct") {
    const correcting = dialog.kind === "correct";
    const close = () => {
      onClose();
    };
    return (
      <Modal
        phone={phone}
        scrollBody
        title={
          correcting
            ? t("web.files.fileView.correctTitle")
            : t("web.files.fileView.chapterTitle")
        }
        onClose={close}
        action={
          dialog.kind === "chapter" && file.task && taskHref ? (
            <Button
              size={size}
              variant="primary"
              render={
                <a
                  href={taskHref}
                  onClick={(event) => {
                    followRouteLink(event, taskHref, onNavigate);
                  }}
                />
              }
            >
              {t.rich("web.files.fileView.openTask", {
                title: file.task.title,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </Button>
          ) : correcting ? (
            <>
              <Button size={size} onClick={close}>
                {t("web.files.fileView.cancel")}
              </Button>
              <Button
                size={size}
                variant="primary"
                disabled={pending || !words.trim()}
                type="submit"
                form={input + "-form"}
              >
                {t("web.files.fileView.saveDescription")}
              </Button>
            </>
          ) : (
            <Button size={size} onClick={close}>
              {t("web.files.fileView.done")}
            </Button>
          )
        }
      >
        {correcting && (
          <form
            noValidate
            id={input + "-form"}
            onSubmit={(event) => {
              event.preventDefault();
              if (!pending && words.trim()) onSubmit(words.trim());
            }}
          >
            <label htmlFor={input}>
              {t("web.files.fileView.descriptionPrompt")}
              <Textarea
                id={input}
                value={words}
                onChange={(event) => {
                  setWords(event.target.value);
                }}
                onKeyDown={(event) => {
                  if (
                    event.key !== "Enter" ||
                    event.shiftKey ||
                    event.nativeEvent.isComposing
                  )
                    return;
                  event.preventDefault();
                  event.currentTarget.form?.requestSubmit();
                }}
              />
            </label>
            <OutcomeLine outcome={outcome} />
          </form>
        )}
        {dialog.kind === "chapter" && file.live && (
          <>
            <Author actor={copy.author} />
            <p dir="auto">{file.live.question}</p>
          </>
        )}
      </Modal>
    );
  }

  const deleting = dialog.kind === "delete";
  const version = "version" in dialog ? dialog.version : copy.number;
  if (deleting) {
    return (
      <DeleteVersionDialog
        file={file}
        version={version}
        phone={phone}
        spaceName={spaceName}
        previewState={deletePreview ?? { status: "idle" }}
        onRetryPreview={onRetryPreview}
        onClose={() => {
          onClose();
        }}
        onSubmit={onSubmit}
        pending={pending}
        outcome={outcome}
        presence={presence}
        restoreFocus={restoreFocus}
      />
    );
  }
  const removing = dialog.kind === "remove";
  const restoring = dialog.kind === "restore";
  return (
    <ConfirmDialog
      {...presence}
      presentation={phone ? "sheet" : "dialog"}
      title={
        removing
          ? t("web.files.fileView.removeTitle")
          : restoring
            ? t("web.files.fileView.restoreTitle")
            : t("web.files.fileView.deleteTitle", { version })
      }
      description={
        removing
          ? file.checks?.[0]
            ? t("web.files.fileView.removeDescription", {
                title: `\u2068${file.checks[0].title}\u2069`,
              })
            : t("web.files.fileView.removeAttachedDescription")
          : restoring
            ? outcome && (outcome.kind !== "pending" || outcome.message)
              ? undefined
              : t("web.files.fileView.restoreDescription")
            : t.rich("web.files.fileView.deleteFallbackDescription", {
                filename: file.filename,
                version,
                size: copy.size,
                ltr: (chunks) => <LtrValue>{chunks}</LtrValue>,
              })
      }
      tone={restoring ? "default" : "danger"}
      finalFocus={restoring ? restoreFocus : undefined}
      confirmLabel={
        removing
          ? t("web.files.fileView.removeConfirm")
          : restoring
            ? t("web.files.fileView.restoreConfirm")
            : t("web.files.fileView.deleteConfirm")
      }
      cancelLabel={
        removing
          ? t("web.files.fileView.removeCancel")
          : restoring
            ? t("web.files.fileView.cancel")
            : t("web.files.fileView.deleteCancel")
      }
      confirmDisabled={
        restoring
          ? outcome?.kind === "pending" ||
            outcome?.kind === "failed" ||
            outcome?.blocked
          : pending || (!removing && !words.trim())
      }
      confirmLoading={restoring ? outcome?.kind === "pending" : pending}
      dismissible={!restoring || outcome?.kind !== "pending"}
      keepOnOutsidePress={words.length > 0}
      onConfirm={() => {
        if (restoring) void restore(onRestore);
        else onSubmit(words.trim());
      }}
      onOpenChange={(open, details) => {
        if (open) return;
        if (restoring) {
          if (details.returnValue === "confirm") details.cancel();
          else onClose(outcome?.kind === "failed" || outcome?.blocked);
        } else if (!pending && details.reason !== "action") {
          onClose();
        }
      }}
    >
      {restoring ? (
        <OutcomeRefresh.Provider value={null}>
          <OutcomeLine
            outcome={outcome}
            onRetry={
              retryRead &&
              (() => {
                void restore(retryRead);
              })
            }
          />
        </OutcomeRefresh.Provider>
      ) : (
        <OutcomeLine outcome={outcome} />
      )}
      {outcome?.limit && (
        <LimitLine
          figure={outcome.limit.figure}
          description={t.rich("web.files.fileView.restoreStorageLimit", {
            setter: outcome.limit.setBy,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
          consequence={t("web.files.fileView.restoreStorageConsequence")}
          end={outcome.limit.end}
        />
      )}
    </ConfirmDialog>
  );
}

export function FileView(props: FileViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const scope = { ...props, webBase: props.webBase ?? frameBase };
  const {
    address,
    state = "ready",
    phone,
    headingLevel,
    onRetry,
    onBack,
    navigation,
  } = props;
  const record = props.files.find(({ id }) => id === address.record);
  const href = fileSource(scope, record?.href);
  const requestedVersion =
    address.compare?.[1] ?? address.version ?? record?.versions[0]?.number;
  const { dialog: offer } = props;
  const target = offer?.subject;
  const matches =
    target &&
    target.namespaceId === scope.namespaceId &&
    target.viewerId === scope.viewerId &&
    target.spaceId === scope.spaceId &&
    target.recordId === record?.id &&
    offer.selectedVersion === requestedVersion;
  const inheritedOperations = useContext(FileOperations);
  const operations = useFileOperations();
  const fileOperations = inheritedOperations ?? operations;
  const { retireOffer, retiredOffers } = fileOperations;
  const offerKey =
    offer &&
    viewStateKey(
      offer.subject.namespaceId,
      offer.subject.viewerId,
      offer.subject.spaceId,
      offer.subject.recordId,
      offer.offerId,
    );
  useLayoutEffect(() => {
    if (offerKey && !matches) retireOffer(offerKey);
  }, [offerKey, matches, retireOffer]);
  const dialog =
    offerKey && matches && !retiredOffers.has(offerKey) ? offer : undefined;
  const unknown = (
    <AddressStateView
      state="unknown"
      phone={phone}
      headingLevel={headingLevel}
      backLabel={t("web.files.fileView.backToSpaces")}
      onBack={onBack}
    />
  );
  const routeAdmitted =
    scope.namespace &&
    navigation.namespace === scope.namespace &&
    isReleased("space_pages", navigation.released) &&
    (record?.href
      ? Boolean(href)
      : fileRoutes.some((route) => routeIsVisible(navigation, route)));
  if (!routeAdmitted) return unknown;
  if (state === "loading")
    return (
      <SpacePageLoading
        page="file-view"
        release={1}
        phone={phone}
        headingLevel={headingLevel}
      />
    );
  if (state === "offline-empty")
    return (
      <AddressStateView
        state="offline"
        phone={phone}
        headingLevel={headingLevel}
        onRetry={onRetry}
      />
    );
  if (state === "error")
    return (
      <PageListState
        title={t("web.files.fileView.errorTitle")}
        line={t("web.files.fileView.errorLine")}
        action={{ label: t("web.files.fileView.tryAgain"), onClick: onRetry }}
        pose="error"
      />
    );
  if (
    !href ||
    !address.record ||
    state === "unknown" ||
    state === "no-access"
  ) {
    if (state === "offline")
      return (
        <AddressStateView
          state="offline"
          phone={phone}
          headingLevel={headingLevel}
          onRetry={onRetry}
        />
      );
    return unknown;
  }
  return (
    <FileOperations.Provider value={fileOperations}>
      <FileRecordView
        key={viewStateKey(
          scope.namespaceId,
          scope.spaceId,
          scope.viewerId,
          address.record,
        )}
        {...scope}
        files={props.files.filter((file) => fileSource(scope, file.href))}
        dialog={dialog}
        retiredDialog={Boolean(props.dialog && !dialog)}
        operations={fileOperations}
      />
    </FileOperations.Provider>
  );
}

function roundPreviewSize(bytes: number, round: (value: number) => number) {
  // The server's smallest preview limit is 1 MB.
  const step = bytes >= 1_000_000_000 ? 100_000_000 : 100_000;
  return round(bytes / step) * step;
}

function FileRecordView({
  namespace,
  spaceId,
  spaceSlug,
  navigation,
  webBase,
  operations,
  phone,
  panel,
  headingLevel,
  paneHeader,
  hideBack,
  state = "ready",
  blockedReason,
  readOnlyNotice,
  spaceBanner,
  address,
  files,
  permissions,
  link: requestedLink,
  mayReportLink,
  showVersions = true,
  canCompare = true,
  viewer,
  viewerId,
  namespaceId,
  allFilesHref,
  tasksHref,
  origin,
  hiddenInitially,
  dialog: offeredDialog,
  retiredDialog,
  fileComments,
  receipt,
  onNavigate: navigate,
  onAddress,
  onDialog,
  onRetry,
  onBack,
  onDownload,
  downloadHref,
  copyHref,
  onAction,
  pinFor,
  onReportLink,
  reportRead,
  onCheckReportLink,
  onPreviewReady,
  plainPreview: selectedPreview,
  plainPreviewActions,
  spaceName,
  deletePreview,
  onPreviewDelete,
}: Omit<FileViewProps, "dialog"> & {
  webBase: string;
  dialog?: FileDialog;
  retiredDialog: boolean;
  operations: ReturnType<typeof useFileOperations>;
}) {
  const t = useTranslations();
  const format = useFormats();
  const dialog = offeredDialog?.action;
  const released = navigation.released;
  const scope = { namespace, spaceId, spaceSlug, navigation, webBase };
  const onNavigate = navigation.onNavigate ?? navigate;
  const canWrite = navigation.permissions?.has("write_content") === true;
  const previews = isReleased("previews", released);
  const pinsReleased = isReleased("pins", released);
  const commentsReleased = isReleased("comments", released);
  const liveView = isReleased("live_view", released);
  const routeHref = (
    href?: string,
    route?: Parameters<typeof allowedRouteHref>[3],
  ) => allowedRouteHref(webBase, navigation, href, route, { spaceId });
  const [copyState, setCopyState] = useState<{
    generation: number;
    target?: string;
    attempt?: object;
    fallback?: string;
    copied?: boolean;
  }>({ generation: 0 });
  const activeView = useContext(FileViewActivity);
  const [source, setSource] = useState(false);
  const [hidden, setHidden] = useState(!!hiddenInitially);
  const [announcement, setAnnouncement] = useState<string>();
  const [failedImages, setFailedImages] = useState<ReadonlySet<string>>(
    new Set(),
  );
  const [failedPlainImage, setFailedPlainImage] = useState<string>();
  const failImage = (src: string) => {
    setFailedImages((failed) => new Set(failed).add(src));
  };
  const rootRef = useRef<HTMLElement>(null);
  const [wide, setWide] = useState(false);
  const versionsRef = useRef<HTMLDivElement>(null);
  const detailsRef = useRef<HTMLDivElement>(null);
  const closePanel = useSidePanelClose();
  const fileId = useId();
  const fileMenu = useRef<HTMLButtonElement>(null);
  const versionsButton = useRef<HTMLButtonElement>(null);
  const [panelOpener, setPanelOpener] = useState<"menu" | "versions">("menu");
  const [sidePanel, setSidePanel] = useState<"versions" | "details">();
  const [pairPickerOpen, setPairPickerOpen] = useState(false);
  const sharing = useRef<AbortController | null>(null);
  const commentsButton = useRef<HTMLButtonElement>(null);
  const restoreOrigin = useRef<HTMLElement>(null);
  const withPinOrigin = usePinUndoOrigin(fileMenu);
  const [dismissedCommentLink, setDismissedCommentLink] = useState<string>();
  const at = files.findIndex(({ id }) => id === address.record);
  const file = files[at];
  const versions =
    file?.versions.filter(({ deleted, tombstone }) => !deleted && !tombstone) ??
    [];
  const comparison = previews && address.compare ? file?.comparison : undefined;
  const difference = comparison?.difference;
  const texts = useMemo(
    () => (difference == null ? undefined : splitDifference(difference)),
    [difference],
  );
  const renderedComparison =
    texts?.changed === true &&
    file?.kindCode === "markdown" &&
    comparison?.sides.every(({ hiddenRuns }) => !hiddenRuns) === true;
  const first =
    previews && address.compare
      ? versions.find(({ number }) => number === address.compare?.[0])
      : undefined;
  const last =
    previews && address.compare
      ? versions.find(({ number }) => number === address.compare?.[1])
      : undefined;
  const comparing = !!first && !!last && first.number !== last.number;
  const [versionsOpen, setVersionsOpen] = useState(false);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [stagedNumber, setStagedNumber] = useState<number>();
  const [scrollSection, setScrollSection] = useState<{
    section: "versions" | "details";
    count: number;
  }>();
  useEffect(() => {
    if (!scrollSection) return;
    const node =
      scrollSection.section === "versions"
        ? versionsRef.current
        : detailsRef.current;
    node?.scrollIntoView({ block: "nearest" });
  }, [scrollSection]);
  useLayoutEffect(() => {
    const element = rootRef.current;
    if (!element || phone || panel) {
      setWide(false);
      return;
    }
    const measure = () => {
      setWide(element.clientWidth >= compareColumnMinWidth);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [phone, panel, comparing]);
  const copy = address.compare
    ? comparing
      ? last
      : undefined
    : address.version === undefined
      ? file?.versions[0]
      : file?.versions.find(({ number }) => number === address.version);
  const opening = Boolean(
    file && !file.removed && copy && !copy.deleted && !copy.tombstone,
  );
  const transferHref =
    opening && file && copy ? downloadHref?.(file, copy) : undefined;
  const mimeType = file && shareType(file.filename);
  const canShare = useSyncExternalStore(
    subscribeToShareCapability,
    () =>
      Boolean(
        phone &&
        transferHref &&
        mimeType &&
        canShareFile(file.filename, mimeType),
      ),
    serverCannotShare,
  );
  useEffect(
    () => () => {
      sharing.current?.abort();
      sharing.current = null;
    },
    [transferHref],
  );
  const addressHref =
    routeHref(copyHref, fileRoutes) ?? fileSource(scope, file?.href);
  const copyTarget =
    file && copy && addressHref
      ? viewStateKey(
          addressHref,
          file.id,
          copy.number,
          ...(address.compare ?? []),
        )
      : undefined;
  if (copyTarget !== copyState.target)
    setCopyState({ target: copyTarget, generation: copyState.generation });
  const link =
    opening &&
    !comparing &&
    requestedLink?.id === file?.id &&
    requestedLink?.version === copy?.number
      ? requestedLink
      : undefined;
  const reviewAddress = routeHref(file?.task?.reviewHref, [
    "task",
    "task_link",
  ]);
  const offline = state === "offline";
  const inactive = offline || !!blockedReason || !canWrite;
  const canLead =
    navigation.spaces?.some(({ id, lead }) => id === spaceId && lead) === true;
  const canDelete =
    !offline && canLead && Boolean(permissions.delete) && !file?.attached;
  const canDeleteVersion = (version: FileCopy) =>
    canDelete && !version.tombstone && !version.deleted;
  const newest = versions[0];
  const canRestore = (version: number) =>
    Boolean(
      !inactive &&
      canLead &&
      permissions.restore &&
      version !== file?.versions[0]?.number &&
      versions.some(({ number }) => number === version),
    );
  const libraryHref = routeHref(allFilesHref, "files");
  const liveHref = liveView
    ? routeHref(file?.live?.href, ["goal_live", "task_live"])
    : undefined;
  const deleteTarget =
    dialog?.kind === "delete"
      ? file?.versions.find(({ number }) => number === dialog.version)
      : undefined;
  const dialogAllowed =
    dialog &&
    (dialog.kind === "chapter"
      ? Boolean(liveHref)
      : dialog.kind === "delete"
        ? Boolean(
            deleteTarget &&
            canDeleteVersion(deleteTarget) &&
            offeredDialog.subject.version === dialog.version,
          )
        : file &&
          copy &&
          opening &&
          !inactive &&
          ((dialog.kind === "restore" &&
            canRestore(dialog.version) &&
            offeredDialog.subject.version === dialog.version) ||
            (dialog.kind === "remove" && permissions.remove && file.attached) ||
            (dialog.kind === "correct" &&
              permissions.correct &&
              !file.attached)));
  const fileOperationKey = (
    kind?: FileAction["kind"],
    targetVersion?: number,
  ) =>
    viewStateKey(
      "file",
      namespaceId,
      viewerId,
      spaceId,
      address.record,
      kind === "delete" && targetVersion !== undefined
        ? targetVersion
        : copy?.number,
      kind,
    );
  const operationKey = fileOperationKey(
    dialog?.kind,
    offeredDialog?.subject.version,
  );
  const repeatOfferId =
    dialogAllowed && !link && repeatsFileAction(dialog.kind)
      ? offeredDialog.offerId
      : undefined;
  const { admitRepeatOffer } = operations;
  useLayoutEffect(() => {
    if (repeatOfferId !== undefined)
      admitRepeatOffer(operationKey, repeatOfferId);
  }, [admitRepeatOffer, operationKey, repeatOfferId]);
  const reviewing = Boolean(
    !inactive &&
    permissions.review &&
    reviewAddress &&
    (copy?.verdict === "to review" ||
      copy?.verdict === "delivered" ||
      file?.versions.some(
        (version) =>
          version.verdict === "to review" || version.verdict === "delivered",
      )),
  );
  const size = phone ? "touch" : "lg";

  function change(next: FileAddress, source?: "keyboard") {
    setSidePanel(undefined);
    setSource(false);
    setHidden(false);
    onAddress(next, source);
  }
  function move(offset: number, source?: "keyboard") {
    const next = files[at + offset];
    if (next) change({ record: next.id }, source);
  }
  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (
      !activeView ||
      link ||
      !file ||
      dialog ||
      sidePanel ||
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      (event.target instanceof Element &&
        event.target.closest(
          'input, textarea, [role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [role="combobox"], [contenteditable="true"]',
        ))
    )
      return;
    if (event.key === "ArrowUp" && at > 0) {
      event.preventDefault();
      move(-1, "keyboard");
    } else if (event.key === "ArrowDown" && at + 1 < files.length) {
      event.preventDefault();
      move(1, "keyboard");
    }
  });
  useEffect(() => {
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  if (link)
    return (
      <LinkCardView
        {...scope}
        key={address.record}
        record={link}
        pin={readerPin(
          pinsReleased ? pinFor?.({ kind: "link", link }) : undefined,
          !inactive && canLead,
        )}
        headingLevel={headingLevel}
        hideFrameNotices={paneHeader}
        hideBack={hideBack}
        panel={panel}
        spaceBanner={spaceBanner}
        fileContext={
          file &&
          copy && {
            backLabel:
              origin?.label ??
              (libraryHref ? t("web.files.fileView.allFiles") : undefined),
            onBack: origin?.onBack ?? onBack,
            role: file.role,
            goal: file.goal,
            workState: workState(t, copy.state, true),
            versions: showVersions
              ? file.versions.map((version) => ({
                  number: version.number,
                  label: version.deleted
                    ? tombstoneText(t, version.deleted)
                    : t("web.files.fileView.fileVersionDate", {
                        version: version.number,
                        date: version.date,
                      }),
                  onOpen: () => {
                    change({ record: file.id, version: version.number });
                  },
                }))
              : [],
          }
        }
        namespaceId={namespaceId}
        viewerId={viewerId}
        phone={phone}
        offline={offline}
        mayReport={mayReportLink && !offline && !blockedReason}
        onReport={onReportLink}
        reportRead={reportRead}
        onCheckReport={onCheckReportLink}
        onNavigate={onNavigate}
        onRetry={onRetry}
      />
    );
  if (file && comparison?.unavailable === "deleted")
    return (
      <DeletedFileComparison
        headingLevel={headingLevel}
        sides={comparison.sides.map((side) => {
          const version = file.versions.find(
            ({ number }) => number === side.number,
          );
          return {
            ...side,
            tombstone:
              version?.tombstone ??
              (version?.deleted && tombstoneText(t, version.deleted)),
          };
        })}
        onBack={() => {
          change({ record: file.id });
        }}
      />
    );
  if (!file || !copy)
    return (
      <AddressStateView
        state="unknown"
        phone={phone}
        headingLevel={headingLevel}
        backLabel={t("web.files.fileView.backToSpaces")}
        onBack={onBack}
      />
    );

  const { task, goal, related, filename, versions: allVersions } = file;
  const currentNumber = copy.number;
  const doc = previews ? file.document : undefined;
  const taskHref = routeHref(task?.href, ["task", "task_link"]);
  const goalHref = routeHref(goal?.href, ["goal", "goal_link"]);
  const relatedHref = routeHref(related?.href);
  const parentHref = routeHref(file.attachedTo?.href);
  const subject = {
    namespace,
    namespaceId,
    viewerId,
    spaceId,
    recordId: file.id,
    version: copy.number,
  };
  const submission = operations.operation(operationKey, repeatOfferId);
  function offer(action: FileAction) {
    setSidePanel(undefined);
    const offerId = crypto.randomUUID();
    const version =
      action.kind === "restore" || action.kind === "delete"
        ? action.version
        : subject.version;
    if (repeatsFileAction(action.kind))
      admitRepeatOffer(fileOperationKey(action.kind, version), offerId);
    if (action.kind === "delete" && file)
      onPreviewDelete?.(file, version, offerId);
    onDialog({
      offerId,
      action,
      selectedVersion: subject.version,
      subject: { ...subject, version },
    });
  }
  const asLink = (href: string | undefined, title: string) =>
    href ? (
      <Link
        href={href}
        onClick={(event) => {
          followRouteLink(event, href, onNavigate);
        }}
      >
        {title}
      </Link>
    ) : (
      title
    );

  const checks = backingChecks(file, copy);
  const pin = readerPin(
    pinsReleased && opening && !comparing
      ? pinFor?.({ kind: "file", file, copy })
      : undefined,
    !inactive && canLead,
  );
  const pinMore = phone ? pin : undefined;
  const offeredComments =
    commentsReleased && permissions.comment && !file.attached;
  const attachedComments =
    fileComments?.fileId === file.id &&
    (!namespaceId || fileComments.record.namespaceId === namespaceId)
      ? fileComments.record
      : undefined;
  const commentNamespace = attachedComments?.namespaceId ?? namespaceId;
  // Drafts belong to the thread across file versions, while a post keeps the version it was written on.
  const commentThread = viewStateKey(
    "file-comment",
    commentNamespace,
    spaceId,
    file.id,
    viewer,
  );
  const canWriteComments = permissions.postComment && opening && !inactive;
  const commentRecord: RecordComments | undefined =
    offeredComments && commentNamespace
      ? {
          namespaceId: commentNamespace,
          recordId: viewStateKey("file", commentNamespace, spaceId, file.id),
          recordLabel: t("web.files.fileView.commentRecordLabel", {
            title: `\u2068${file.title}\u2069`,
          }),
          comments: file.comments ?? [],
          viewerId: viewer,
          onRetry,
          ...attachedComments,
          outcomes:
            attachedComments?.outcomes ??
            operations.commentOutcomes.get(commentThread),
          status: offline ? "offline" : (attachedComments?.status ?? "ready"),
          readOnlyReason:
            (!opening ? t("web.files.fileView.readOnlyComment") : undefined) ??
            attachedComments?.readOnlyReason ??
            blockedReason,
          onSend: canWriteComments
            ? attachedComments
              ? attachedComments.onSend
              : ({ text, ...metadata }) =>
                  operations.sendComment(
                    commentThread,
                    viewStateKey(commentThread, metadata.replyToId, text),
                    () =>
                      onAction(
                        file,
                        { kind: "comments", ...metadata },
                        text,
                        subject,
                      ),
                    metadata.replyToId,
                  )
            : undefined,
          onEdit: canWriteComments ? attachedComments?.onEdit : undefined,
          onDelete: canWriteComments ? attachedComments?.onDelete : undefined,
          onRemoveText:
            opening && !offline ? attachedComments?.onRemoveText : undefined,
        }
      : undefined;
  const commentLink = commentRecord?.linkedCommentId;
  const commentLinkKey = commentLink && `${file.id}:${commentLink}`;
  const linked = commentLinkKey && dismissedCommentLink !== commentLinkKey;

  const original = file.versions.at(-1)?.author ?? copy.author;
  const originalDescription =
    file.description ?? file.versions.at(-1)?.picture?.description;
  const description =
    file.correctedDescription?.text ??
    copy.picture?.description ??
    file.description;
  const pictureLabel = (picture: NonNullable<FileCopy["picture"]>) =>
    file.correctedDescription?.text ??
    picture.description ??
    file.description ??
    [file.title, file.kind, file.detail ?? picture.detail].join(" · ");
  const pinned = pinsReleased
    ? file.pins?.find(({ version }) => version === copy.number)
    : undefined;
  const roleFact = file.role && {
    label: t("web.files.fileView.factRole"),
    value: file.role,
  };
  const relatedFacts: Fact[] = [
    ...(task
      ? [
          {
            label: t("web.files.fileView.factTask"),
            value: asLink(taskHref, task.title),
            detail: task.key,
          },
        ]
      : []),
    ...(goal
      ? [
          {
            label: t("web.files.fileView.factGoal"),
            value: asLink(goalHref, goal.title),
          },
        ]
      : []),
    ...(file.attachedTo
      ? [
          {
            label: t(parentLabelKeys[file.attachedTo.kind]),
            value: asLink(parentHref, file.attachedTo.title),
            detail: file.attachedTo.detail,
          },
        ]
      : []),
    ...(related
      ? [
          {
            label: t("web.files.fileView.factRelated"),
            value: asLink(relatedHref, related.title),
          },
        ]
      : []),
  ];
  const facts: Fact[] = [
    {
      label: t("web.files.fileView.factKind"),
      value: file.kind,
      detail: file.detail && keepTogether(file.detail),
    },
    ...(copy.size
      ? [
          {
            label: t("web.files.fileView.factSize"),
            value: keepTogether(copy.size),
            detail:
              copy.size === "Stored"
                ? undefined
                : t("web.files.fileView.stored"),
          },
        ]
      : []),
    ...(roleFact ? [roleFact] : []),
    {
      label: file.attached
        ? t("web.files.fileView.factAttachedBy")
        : t("web.files.fileView.factMadeBy"),
      value: <Author actor={copy.author} />,
      detail: keepTogether(copy.date),
    },
    ...(task?.sponsor && !file.attached
      ? [
          {
            label: t("web.files.fileView.factFor"),
            value: <Person name={task.sponsor} former={task.sponsorFormer} />,
          },
        ]
      : []),
    ...relatedFacts,
  ];
  const verifiedChecks: GoalCheck[] = (copy.verified ?? []).map((entry) => {
    const who = entry.state === "unchecked" ? undefined : entry.who;
    const proofHref = entry.evidence?.trim()
      ? (reviewAddress ?? taskHref)
      : undefined;
    const checker =
      copy.author.name === who
        ? copy.author
        : file.versions.find(({ author }) => author.name === who)?.author;
    return {
      id: entry.id,
      title: entry.title,
      state: entry.state,
      finding: [entry.words, entry.evidence].filter(Boolean).join(" — "),
      proof: proofHref
        ? { href: proofHref, label: t("web.files.fileView.seeProof") }
        : undefined,
      summary: entry.when ?? "",
      badge: who ? { name: who, tint: checker?.tint } : undefined,
      by:
        checker?.agent || checker?.harness
          ? {
              kind: "agent",
              name: checker.name,
              ...(checker.harness
                ? { harness: { harness: checker.harness } }
                : {}),
            }
          : who
            ? {
                kind: "action",
                actor: who,
                action: t("web.files.fileView.checked"),
                date: entry.when,
              }
            : undefined,
    };
  });
  const openCompare = () => {
    const latest = versions[0];
    const earlier = versions[1];
    if (latest && earlier)
      change({
        record: file.id,
        version: latest.number,
        compare: [earlier.number, latest.number],
      });
  };
  function rememberRestoreOrigin(event: SyntheticEvent<HTMLElement>) {
    restoreOrigin.current = event.currentTarget;
  }
  function restoreControls(version: number) {
    if (phone || !canRestore(version)) return;
    return (
      <Button
        size="sm"
        variant="ghost"
        aria-label={t("web.files.fileView.restoreVersionLabel", { version })}
        onClick={(event) => {
          rememberRestoreOrigin(event);
          offer({ kind: "restore", version });
        }}
      >
        {t("web.files.fileView.restoreRow")}
      </Button>
    );
  }
  function deleteControls(version: FileCopy) {
    if (!canDeleteVersion(version)) return;
    return (
      <Button
        size={phone ? "touch" : "sm"}
        variant="ghost"
        aria-label={t("web.files.fileView.deleteVersionLabel", {
          version: version.number,
        })}
        onClick={(event) => {
          rememberRestoreOrigin(event);
          offer({ kind: "delete", version: version.number });
        }}
      >
        {t("web.files.fileView.deleteRow")}
      </Button>
    );
  }
  const candidate = opening && !comparing ? selectedPreview : undefined;
  const plainState = candidate && plainPreviewState(candidate);
  const plainImageKey = candidate?.grant?.address
    ? viewStateKey(file.id, copy.number, candidate.grant.address)
    : undefined;
  const plainImageFailed =
    plainImageKey !== undefined &&
    failedPlainImage === plainImageKey &&
    !candidate?.text &&
    !candidate?.listing;
  const plainPreview =
    plainState === "fallback" &&
    file.text !== undefined &&
    candidate?.preview?.reason === "no_preview" &&
    !candidate.fault &&
    ["markdown", "plain_text", "code", "json", "csv"].includes(candidate.kind)
      ? undefined
      : candidate;
  const preparing =
    plainState === "preparing" ||
    (!plainPreview && file.preview === "preparing");
  const pageTray =
    plainViewerRendition(plainPreview) === "pages" && !plainPreview?.text;
  const staged =
    opening &&
    previews &&
    !comparing &&
    (plainPreview
      ? plainState !== "viewer" || plainImageFailed
      : preparing ||
        (file.text === undefined &&
          (file.preview === "unsupported" ||
            (!file.preview &&
              !source &&
              !copy.picture &&
              !copy.preview &&
              !doc))));
  // A preview turning ready replaces the sheet; Details the person opened there must stay open.
  if (stagedNumber !== (staged ? currentNumber : undefined)) {
    setStagedNumber(staged ? currentNumber : undefined);
    if (stagedNumber === currentNumber && detailsOpen && !comparing && !panel) {
      setDetailsOpen(false);
      // Versions opened from the menu is the later choice.
      if (!sidePanel) {
        setPanelOpener("menu");
        setSidePanel("details");
      }
    }
  }
  const hasWaitingVersion = file.versions.some(
    (version) =>
      !version.deleted && !version.tombstone && version.verdict === "to review",
  );
  function openSection(
    section: "versions" | "details",
    opener: "menu" | "versions" = "menu",
  ) {
    if (staged && section === "details") {
      if (linked) setDismissedCommentLink(commentLinkKey);
      if (dialog) onDialog();
      setSidePanel(undefined);
      setDetailsOpen(true);
      return;
    }
    if (!panel || staged) {
      setPanelOpener(opener);
      if (linked) setDismissedCommentLink(commentLinkKey);
      if (dialog) onDialog();
      setSidePanel(section);
      return;
    }
    if (section === "versions") setVersionsOpen(true);
    else setDetailsOpen(true);
    setScrollSection((prev) => ({ section, count: (prev?.count ?? 0) + 1 }));
  }
  const versionsLabel = t("web.files.fileView.versionsLabel");
  const detailsLabel = t("web.files.fileView.detailsLabel");
  const selectedWorkWarning = workState(t, copy.state, true);
  const compareAction =
    canCompare && previews && !comparing && versions.length >= 2 ? (
      <Button
        size={size}
        variant="ghost"
        leadingIcon={GitCompareArrows}
        onClick={openCompare}
      >
        {t("web.files.fileView.compare")}
      </Button>
    ) : undefined;
  function versionRows(inCompare: boolean) {
    const choices = inCompare ? versions : allVersions;
    return (
      <RowGroup
        className={staged && !inCompare ? css.sheetVersions : undefined}
      >
        {choices.map((version) => {
          const tombstone =
            version.tombstone ??
            (version.deleted && tombstoneText(t, version.deleted));
          const current = !tombstone && version.number === newest?.number;
          const selected =
            version.number === (inCompare ? first?.number : currentNumber);
          const compareTarget =
            inCompare && !current && version.number === last?.number;
          const href = inCompare ? undefined : routeHref(version.href, "file");
          const open = () => {
            change(
              inCompare && newest && version.number !== newest.number
                ? {
                    record: subject.recordId,
                    compare: [version.number, newest.number],
                  }
                : { record: subject.recordId, version: version.number },
            );
          };
          const warning = workState(t, version.state);
          const content = tombstone ? (
            <span className={css.versionLabel}>
              <span className={css.tombstoneReason}>{tombstone}</span>
            </span>
          ) : (
            <>
              <span className={css.versionLabel}>
                <VisuallyHidden>
                  {t("web.files.fileView.fileVersion", {
                    version: version.number,
                  })}{" "}
                  ·{" "}
                </VisuallyHidden>
                <LtrValue>{keepTogether(version.date)}</LtrValue>
              </span>
              {!inCompare &&
                (version.verdict === "to review" ? (
                  <Dot
                    word={t("web.files.fileView.verdictToReview")}
                    tone="attention"
                  />
                ) : (
                  warning && <Dot word={warning} tone="risk" />
                ))}
              {current && <span>{t("web.files.fileView.now")}</span>}
              {compareTarget && (
                <span>{t("web.files.fileView.compareTo")}</span>
              )}
              {version.author.agent || version.author.harness ? (
                <SheetAgentMark actor={version.author} labelled />
              ) : (
                <Face name={version.author.name} size="sm" />
              )}
            </>
          );
          const trigger = {
            className: css.versionOpen,
            "aria-current": selected || undefined,
          };
          return (
            <div
              key={version.number}
              className={css.versionRow}
              data-selected={selected || undefined}
            >
              {href ? (
                <a
                  {...trigger}
                  href={href}
                  onClick={(event) => {
                    followRouteLink(event, href, open);
                  }}
                >
                  {content}
                </a>
              ) : (
                <button {...trigger} type="button" onClick={open}>
                  {content}
                </button>
              )}
              {!inCompare &&
                (restoreControls(version.number) ||
                  canDeleteVersion(version)) && (
                  <span className={css.versionActions}>
                    {restoreControls(version.number)}
                    {deleteControls(version)}
                  </span>
                )}
            </div>
          );
        })}
      </RowGroup>
    );
  }
  const versionsList = showVersions && (
    <div ref={versionsRef} className={css.versions}>
      <FoldRow
        open={versionsOpen}
        onOpenChange={setVersionsOpen}
        label={
          <span className={css.foldLabel}>
            <span>{versionsLabel}</span>
            <span className={css.foldCount}>{file.versions.length}</span>
            {!versionsOpen && hasWaitingVersion && (
              <Dot
                word={t("web.files.fileView.verdictToReview")}
                tone={reviewing ? "attention" : "quiet"}
              />
            )}
          </span>
        }
        action={versionsOpen ? compareAction : undefined}
      >
        <section aria-label={versionsLabel}>{versionRows(false)}</section>
      </FoldRow>
    </div>
  );
  const sheetFacts = (
    roleFact ? [roleFact, ...relatedFacts] : relatedFacts
  ).map(({ label, value }) => ({ label, value }));
  const sheetDetails =
    showVersions ||
    sheetFacts.length > 0 ||
    pinned ||
    checks?.length ||
    verifiedChecks.length ||
    (liveHref && file.live);
  const versionState = copy.verdict
    ? t(verdictLowerKeys[copy.verdict])
    : copy.state && fileStateLabel(t, copy.state);
  const versionSummary = copy.result
    ? copy.verdict
      ? t("web.files.fileView.versionWithResultVerdict", {
          version: copy.number,
          result: copy.result,
          verdict: t(verdictLowerKeys[copy.verdict]),
        })
      : t("web.files.fileView.versionWithResult", {
          version: copy.number,
          result: copy.result,
        })
    : versionState
      ? t("web.files.fileView.versionWithState", {
          version: copy.number,
          state: versionState,
        })
      : t("web.files.fileView.fileVersion", { version: copy.number });
  const detailsBody = (
    <>
      {opening && (
        <div className={css.versionDetails}>
          {showVersions && <p>{versionSummary}</p>}
          {copy.verdict && workState(t, copy.state) && (
            <p>{workState(t, copy.state)}</p>
          )}
          {copy.restoredFrom && (
            <p>
              {t.rich("web.files.fileView.restoredFrom", {
                version: copy.restoredFrom,
                name: personLabel(t, copy.author),
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
          {copy.scanned === false && (
            <p>{t("web.files.fileView.notScanned")}</p>
          )}
        </div>
      )}
      {staged ? (
        <SheetFacts facts={sheetFacts} />
      ) : (
        <FactList
          variant="detail"
          className={css.facts}
          facts={facts.map(({ detail, value, ...fact }) => ({
            ...fact,
            value: detail ? (
              <span className={css.inlineFact}>
                {value} <span>· {detail}</span>
              </span>
            ) : (
              value
            ),
          }))}
        />
      )}
      {file.correctedDescription && originalDescription && (
        <FoldRow
          label={t("web.files.fileView.originalDescription")}
          variant="inline"
        >
          <p>
            <strong>
              {t.rich("web.files.fileView.descriptionBy", {
                name: personLabel(t, original),
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </strong>{" "}
            · {originalDescription}
          </p>
        </FoldRow>
      )}
      {pinned && (
        <p className={css.note}>
          <span>
            {t.rich("web.files.fileView.pinnedNote", {
              place: pinned.place,
              by: pinned.by,
              version: copy.number,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        </p>
      )}
      {((!staged && showVersions) ||
        Boolean(checks?.length) ||
        (staged && verifiedChecks.length > 0) ||
        Boolean(liveHref && file.live)) && (
        <section
          className={css.evidence}
          aria-label={t("web.files.fileView.whatItBacks")}
        >
          <div className={css.sectionHead}>
            <h2>{t("web.files.fileView.whatItBacks")}</h2>
          </div>
          {checks?.length ? (
            <Evidence
              checks={checks}
              title={goal?.title ?? t("web.files.fileView.goalChecks")}
              fileFinding
              phone={phone}
              proofHref={(check) =>
                check.proof?.href
                  ? allowedSourceHref(
                      webBase,
                      navigation,
                      check.proof.href,
                      ["goal", "goal_link", ...fileRoutes],
                      { spaceId },
                    )
                  : goalHref
              }
            />
          ) : (
            !staged && <p>{t("web.files.fileView.noChecksLinked")}</p>
          )}
          {opening &&
            verifiedChecks.length > 0 &&
            !copy.restoredFrom &&
            copy.basis > 1 && (
              <FoldRow
                label={t("web.files.fileView.verifiedFoldLabel", {
                  passed: verifiedChecks.filter(
                    ({ state }) => state === "passed",
                  ).length,
                  total: verifiedChecks.length,
                })}
                variant="inline"
              >
                <Evidence
                  checks={verifiedChecks}
                  title={task?.title ?? t("web.files.fileView.verifiedItems")}
                  phone={phone}
                  proofHref={(check) => check.proof?.href}
                />
              </FoldRow>
            )}
          {liveHref && file.live && (
            <Link
              className={css.factLink}
              render={<button type="button" />}
              onClick={() => {
                offer({ kind: "chapter" });
              }}
            >
              {t("web.files.fileView.chapterTitle")}
            </Link>
          )}
        </section>
      )}
    </>
  );

  const download = () => {
    onDownload?.(file, copy);
    setAnnouncement(file.filename);
  };
  const actionSize = phone || staged ? "page-action" : "sm";
  async function transfer() {
    if (!canShare || !transferHref || !mimeType) {
      download();
      return;
    }
    if (sharing.current) return;
    const controller = new AbortController();
    sharing.current = controller;
    try {
      await shareFile(transferHref, filename, mimeType, controller.signal);
    } catch (error) {
      if (
        !controller.signal.aborted &&
        !(error instanceof DOMException && error.name === "AbortError")
      )
        download();
    } finally {
      if (sharing.current === controller) sharing.current = null;
    }
  }
  const sourceText = (revision: FileCopy) => revision.source ?? "";
  const imageLabel = description ?? file.title;
  function comparisonLayer(
    revision?: FileCopy,
  ): ImageCompareProps["before"] | undefined {
    const picture = revision?.picture;
    if (picture)
      return {
        content: <Picture picture={picture} label={pictureLabel(picture)} />,
      };
    const preview = revision?.preview;
    if (preview?.kind === "image" && "src" in preview)
      return { src: preview.src, alt: imageLabel };
  }
  const beforeImage = comparisonLayer(first);
  const afterImage = comparisonLayer(last);
  const imageUnavailable = [beforeImage, afterImage].some(
    (image) => image && "src" in image && failedImages.has(image.src),
  );
  let preview: ReactNode;
  let isNoPreview = false;
  let mediaTray = false;
  let comparisonDownloadsCopy = false;
  const previewMoment = (
    title: string,
    description: ReactNode,
    action?: ReactNode,
    preparing = false,
  ) => {
    const Mark = preparing ? LoaderCircle : FileX2;
    return (
      <div className={css.previewMoment}>
        <span className={css.previewMark}>
          <Mark size={24} aria-hidden="true" />
        </span>
        <h2>{title}</h2>
        <p>{description}</p>
        {action}
      </div>
    );
  };
  const extension = file.filename.match(/\.[^.]+$/u)?.[0];
  const noPreviewLine = (text: ReactNode) => (
    <div className={css.noPreviewLine}>
      <span>{text}</span>
    </div>
  );
  const noPreview = noPreviewLine(
    copy.size
      ? t("web.files.fileView.noPreviewDescription", {
          kind: file.kind,
          extra: extension ?? file.detail ?? file.filename,
          size: copy.size,
        })
      : t("web.files.fileView.noPreviewDescriptionNoSize", {
          kind: file.kind,
          extra: extension ?? file.detail ?? file.filename,
        }),
  );
  if (commentRecord?.unavailableLink) {
    return (
      <AddressStateView
        state="unknown"
        phone={phone}
        headingLevel={headingLevel}
        onBack={onBack}
      />
    );
  }

  const isCodeText =
    file.kindCode === "code" ||
    file.kindCode === "json" ||
    file.kindCode === "csv";
  const textDir = isCodeText ? "ltr" : "auto";
  const textPreview = (text: string) => (
    <div className={css.sourceText} data-code={isCodeText || undefined}>
      <pre dir={textDir}>{text}</pre>
    </div>
  );

  if (!opening) {
    preview = previewMoment(
      file.removed
        ? t("web.files.fileView.attachmentRemoved")
        : t("web.files.fileView.versionDeleted", { version: copy.number }),
      copy.tombstone ??
        (copy.deleted
          ? t.rich("web.files.tombstone.deletedRich", {
              by: copy.deleted.by,
              date: copy.deleted.date,
              reason: copy.deleted.reason,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t("web.files.fileView.removedDescription")),
    );
  } else if (
    comparing &&
    beforeImage &&
    afterImage &&
    comparison?.unavailable !== "deleted"
  ) {
    if (imageUnavailable)
      preview = noPreviewLine(t("web.files.fileView.noComparisonDescription"));
    else {
      mediaTray = true;
      preview = (
        <ImageCompare
          key={viewStateKey(first.number, last.number)}
          before={beforeImage}
          after={afterImage}
          beforeLabel={t("web.files.fileView.fileVersion", {
            version: first.number,
          })}
          afterLabel={t("web.files.fileView.fileVersion", {
            version: last.number,
          })}
          onImageError={failImage}
        />
      );
    }
  } else if (comparison && comparing) {
    comparisonDownloadsCopy =
      Boolean(comparison.unavailable || !texts) &&
      comparison.sides.some(
        ({ number, download }) => number === copy.number && download,
      );
    preview = (
      <FileComparisonContent
        file={{ ...file, comparison }}
        texts={texts}
        rendered={renderedComparison && !source}
        dir={textDir}
      />
    );
  } else if (!previews) {
    if (file.text !== undefined) {
      preview = textPreview(file.text);
    } else {
      isNoPreview = true;
      preview = noPreviewLine(
        <CapabilityLine cause="unsupported">
          {t("web.files.fileView.previewsUnsupported", {
            brand: t("brand"),
          })}
        </CapabilityLine>,
      );
    }
  } else if (plainPreview && plainState === "viewer") {
    mediaTray = !plainPreview.text && !plainPreview.listing;
    preview = (
      <PlainPreviewViewer
        key={copy.number}
        data={plainPreview}
        actions={plainPreviewActions}
        file={{ ...file, description }}
        onLoadFailed={(failed) => {
          setFailedPlainImage(failed ? plainImageKey : undefined);
        }}
      />
    );
  } else if (file.preview === "unsupported" && file.text === undefined) {
    isNoPreview = true;
    preview = noPreview;
  } else if (comparing) {
    isNoPreview = true;
    preview = noPreviewLine(t("web.files.fileView.noComparisonDescription"));
  } else if (source) preview = textPreview(sourceText(copy));
  else if (copy.picture) {
    mediaTray = true;
    preview = (
      <Picture picture={copy.picture} label={pictureLabel(copy.picture)} />
    );
  } else if (copy.preview?.kind === "image" && "src" in copy.preview) {
    const src = copy.preview.src;
    if (failedImages.has(src)) {
      isNoPreview = true;
      preview = noPreview;
    } else {
      mediaTray = true;
      preview = (
        <img
          className={css.realImage}
          src={src}
          alt={description ?? file.title}
          onError={() => {
            failImage(src);
          }}
        />
      );
    }
  } else if (copy.preview)
    preview = <FileThumbnail preview={copy.preview} fit="wide" />;
  else if (doc)
    preview = (
      <Paper
        className={css.paper}
        doc={doc}
        version={copy.basis}
        after={
          hidden &&
          file.hiddenText && (
            <div className={css.hiddenText}>
              <h3>{t("web.files.fileView.hiddenText")}</h3>
              <blockquote>{file.hiddenText}</blockquote>
            </div>
          )
        }
      />
    );
  else if (file.text !== undefined) preview = textPreview(file.text);
  else {
    isNoPreview = true;
    preview = noPreview;
  }

  const canDownload = opening && onDownload && !comparisonDownloadsCopy;
  const canTransfer = canDownload || (canShare && onDownload);
  const transferLabel = canShare
    ? comparisonDownloadsCopy
      ? t("web.files.fileView.shareOrSaveVersion", { version: copy.number })
      : t("web.files.fileView.shareOrSave")
    : t("web.files.fileView.download");
  const downloadButton = canDownload && (
    <Button
      size={actionSize}
      variant={reviewing || !phone ? "secondary" : "primary"}
      leadingIcon={Download}
      onClick={download}
    >
      {t("web.files.fileView.download")}
    </Button>
  );
  const primary = opening && (reviewing || canTransfer) && (
    <Button
      size={phone && comparing ? size : actionSize}
      variant="primary"
      leadingIcon={reviewing || canShare ? undefined : Download}
      render={
        reviewing && reviewAddress ? (
          <a
            href={reviewAddress}
            onClick={(event) => {
              followRouteLink(event, reviewAddress, onNavigate);
            }}
          />
        ) : undefined
      }
      onClick={reviewing ? undefined : transfer}
    >
      {reviewing ? t("web.files.fileView.openReview") : transferLabel}
    </Button>
  );

  const taskBackHref = routeHref(tasksHref, "tasks") ?? taskHref;
  const backHref =
    !comparing && !origin ? (libraryHref ?? taskBackHref) : undefined;
  const back = comparing
    ? () => {
        change({ record: file.id });
      }
    : (origin?.onBack ?? onBack);
  const moreTrigger = (
    <IconButton
      className={css.phoneControl}
      icon={Ellipsis}
      label={t("web.files.fileView.moreFileActions")}
      ref={fileMenu}
      onFocus={rememberRestoreOrigin}
      onClick={rememberRestoreOrigin}
    />
  );
  function copyLink() {
    if (!addressHref || !copyTarget || !copy) return;
    const url = new URL(addressHref, window.location.origin);
    if (address.compare) {
      url.searchParams.delete("v");
      url.searchParams.set("compare", address.compare.join(".."));
    } else {
      url.searchParams.delete("compare");
      url.searchParams.set("v", String(copy.number));
    }
    const attempt = {};
    setCopyState((current) => ({
      target: copyTarget,
      attempt,
      generation: current.generation + 1,
    }));
    const finish = (copied: boolean, fallback?: string) => {
      setCopyState((current) =>
        current.target === copyTarget && current.attempt === attempt
          ? {
              target: copyTarget,
              generation: current.generation,
              copied,
              fallback,
            }
          : current,
      );
    };
    void copyText(url.href).then(
      () => {
        finish(true);
      },
      () => {
        finish(false, url.href);
      },
    );
  }
  type FileMenuAction = { label: string; run: () => void; disabled?: boolean };
  const previewActions: FileMenuAction[] = [];
  const transferInMenu = phone && reviewing && canTransfer;
  if (
    previews &&
    opening &&
    !comparing &&
    !plainPreview &&
    !file.preview &&
    doc
  ) {
    const label = t("web.files.fileView.renderedPreview");
    previewActions.push({
      label: source ? label : t("web.files.fileView.source"),
      run: () => {
        setSource((shown) => !shown);
      },
    });
  }
  if (
    previews &&
    opening &&
    !plainPreview &&
    !file.preview &&
    file.hiddenText &&
    !source
  ) {
    previewActions.push({
      label: hidden
        ? t("web.files.fileView.hideHiddenText")
        : t("web.files.fileView.showHiddenText"),
      run: () => {
        setHidden((shown) => !shown);
      },
    });
  }
  const beforePins: FileMenuAction[] = [];
  if (phone && commentRecord)
    beforePins.push({
      label: commentCount(commentRecord)
        ? commentLauncher(t, commentRecord)
        : t("web.files.fileView.comments"),
      run: () => {
        offer({ kind: "comments" });
      },
    });
  if (at + 1 < files.length)
    beforePins.push({
      label: t("web.files.fileView.nextFile"),
      run: () => {
        move(1);
      },
    });
  const fileActions: FileMenuAction[] = [];
  if (showVersions)
    fileActions.push({
      label: t("web.files.fileView.versionsLabel"),
      run: () => {
        openSection("versions");
      },
    });
  fileActions.push({
    label: detailsLabel,
    run: () => {
      openSection("details");
    },
  });
  fileActions.push({ label: t("web.files.fileView.copyLink"), run: copyLink });
  if (canDeleteVersion(copy))
    fileActions.push({
      label: t("web.files.fileView.deleteMenu", { version: copy.number }),
      run: () => {
        offer({ kind: "delete", version: copy.number });
      },
    });
  if (opening && canRestore(copy.number))
    fileActions.push({
      label: t("web.files.fileView.restoreRow"),
      run: () => {
        offer({ kind: "restore", version: copy.number });
      },
    });
  if (at > 0)
    fileActions.push({
      label: t("web.files.fileView.previousFile"),
      run: () => {
        move(-1);
      },
    });
  if (opening && !inactive) {
    if (permissions.remove && file.attached)
      fileActions.push({
        label: t("web.files.fileView.removeMenu"),
        disabled: inactive,
        run: () => {
          offer({ kind: "remove" });
        },
      });
    if (permissions.correct && !file.attached)
      fileActions.push({
        label: t("web.files.fileView.correctMenu"),
        disabled: inactive,
        run: () => {
          offer({ kind: "correct" });
        },
      });
  }
  const scanNotice = file.scanReason && opening && (
    <ScanNotice
      variant="header"
      className={staged ? sheetCss.scanNotice : undefined}
      presentation={phone ? "sheet" : "popover"}
      reason={file.scanReason}
    />
  );
  const changePin = pinMore?.onTargetChange;
  const sheetActions = (actions: readonly FileMenuAction[]) =>
    actions.map(({ label, run, disabled }) => (
      <PhoneSheetAction key={label} disabled={disabled} onClick={run}>
        {label}
      </PhoneSheetAction>
    ));
  const menuActions = (actions: readonly FileMenuAction[]) =>
    actions.map(({ label, run, disabled }) => (
      <MenuItem key={label} disabled={disabled} onSelect={run}>
        {label}
      </MenuItem>
    ));
  const more = pinMore ? (
    <PinMoreSheet
      key={`${file.id}:${String(copy.number)}`}
      {...pinMore}
      onTargetChange={
        changePin
          ? (...change) => withPinOrigin(() => changePin(...change))
          : undefined
      }
      trigger={moreTrigger}
      beforePins={sheetActions(beforePins)}
      actions={
        <>
          {sheetActions(fileActions)}
          {transferInMenu && (
            <PhoneSheetAction
              onClick={() => {
                void transfer();
              }}
            >
              {transferLabel}
            </PhoneSheetAction>
          )}
          {sheetActions(previewActions)}
        </>
      }
    />
  ) : (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger render={moreTrigger} />
      <MenuContent aria-label={t("web.files.fileView.fileActions")}>
        {menuActions(beforePins)}
        {!phone && pin && (
          <PinMenuItems
            targets={pin.targets}
            origin={fileMenu}
            onTargetChange={
              pin.onTargetChange
                ? (...change) =>
                    withPinOrigin(() => pin.onTargetChange?.(...change))
                : undefined
            }
          />
        )}
        {menuActions(fileActions)}
        {transferInMenu && (
          <MenuItem
            onSelect={() => {
              void transfer();
            }}
          >
            {transferLabel}
          </MenuItem>
        )}
        {menuActions(previewActions)}
      </MenuContent>
    </Menu>
  );
  const commentsCount = commentRecord ? (commentCount(commentRecord) ?? 0) : 0;
  const backLabel = comparing
    ? t("web.files.fileView.backToFile")
    : (origin?.label ??
      (libraryHref
        ? t("web.files.fileView.allFiles")
        : taskBackHref
          ? t("web.files.fileView.backToTasks")
          : t("web.files.fileView.goBack")));
  const commentsAction = commentRecord && (
    <Button
      ref={commentsButton}
      size="sm"
      variant="ghost"
      className={css.countButton}
      leadingIcon={MessageSquare}
      aria-label={
        commentsCount > 0
          ? `${t("web.files.fileView.comments")} ${String(commentsCount)}`
          : t("web.files.fileView.comments")
      }
      onClick={() => {
        offer({ kind: "comments" });
      }}
    >
      {commentsCount > 0 ? commentsCount : undefined}
    </Button>
  );
  const desktopBack = (
    <Button
      className={css.back}
      size="sm"
      variant="ghost"
      leadingIcon={ArrowLeft}
      onClick={backHref ? undefined : back}
      render={
        backHref ? (
          <a
            href={backHref}
            onClick={(event) => {
              followRouteLink(event, backHref, onNavigate);
            }}
          />
        ) : undefined
      }
    >
      {backLabel}
    </Button>
  );
  const phoneBack =
    closePanel && !comparing ? (
      <button
        type="button"
        className={css.phoneBack}
        aria-label={backLabel}
        onClick={closePanel}
      >
        <Icon icon={ArrowLeft} />
      </button>
    ) : backHref ? (
      <a
        className={css.phoneBack}
        href={backHref}
        aria-label={backLabel}
        onClick={(event) => {
          followRouteLink(event, backHref, onNavigate);
        }}
      >
        <Icon icon={ArrowLeft} />
      </a>
    ) : (
      <button
        type="button"
        className={css.phoneBack}
        aria-label={backLabel}
        onClick={back}
      >
        <Icon icon={ArrowLeft} />
      </button>
    );
  const desktopBar = !paneHeader && !phone && (
    <div className={css.topBar}>
      {(!hideBack || comparing) && <div>{desktopBack}</div>}
      <div className={css.barRow}>
        {headingLevel === 2 ? (
          <h2 id={fileId} className={css.pageTitle}>
            {file.title}
          </h2>
        ) : (
          <h1 id={fileId} className={css.pageTitle}>
            {file.title}
          </h1>
        )}
        <div className={css.barActions}>
          {commentsAction}
          {showVersions && (
            <Button
              ref={versionsButton}
              size="sm"
              variant="ghost"
              className={css.countButton}
              leadingIcon={History}
              aria-label={`${t("web.files.fileView.versionsLabel")} ${String(file.versions.length)}`}
              onClick={() => {
                openSection("versions", "versions");
              }}
            >
              {file.versions.length}
            </Button>
          )}
          {more}
          {downloadButton}
          {reviewing && primary}
        </div>
      </div>
    </div>
  );
  const phoneHeader = phone && !paneHeader && (
    <div className={css.phoneHeaderRow} data-phone-header="">
      {phoneBack}
      {headingLevel === 2 ? (
        <h2 id={fileId} className={css.phoneHeaderTitle}>
          {file.title}
        </h2>
      ) : (
        <h1 id={fileId} className={css.phoneHeaderTitle}>
          {file.title}
        </h1>
      )}
      {more}
    </div>
  );
  const descriptionBlock = opening && description && (
    <div className={css.description}>
      <div className={css.descriptionByline}>
        {file.correctedDescription ? (
          <>
            <Face name={file.correctedDescription.by} size="sm" />
            {original.agent || original.harness ? (
              t.rich("web.files.fileView.correctedBylineAgent", {
                name: file.correctedDescription.by,
                original: original.name,
                v: (chunks) => <bdi>{chunks}</bdi>,
                by: (chunks) => <span>{chunks}</span>,
                who: (chunks) => (
                  <AgentName name={original.name} harness={original.harness}>
                    {chunks}
                  </AgentName>
                ),
                agent: (chunks) => (
                  <Agent {...original} small label labelContent={chunks} />
                ),
              })
            ) : (
              <span>
                {t.rich("web.files.fileView.correctedBylinePerson", {
                  name: file.correctedDescription.by,
                  original: personLabel(t, original),
                  v: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </span>
            )}
          </>
        ) : copy.author.agent || copy.author.harness ? (
          t.rich("web.files.fileView.descriptionByAgent", {
            name: copy.author.name,
            who: (chunks) => (
              <AgentName
                name={copy.author.name}
                bareName={copy.author.bareName}
                harness={copy.author.harness}
              >
                {chunks}
              </AgentName>
            ),
            agent: (chunks) => (
              <Agent {...copy.author} small label labelContent={chunks} />
            ),
          })
        ) : (
          <>
            <Face size="sm" name={copy.author.name} />
            <span>
              {t.rich("web.files.fileView.descriptionBy", {
                name: personLabel(t, copy.author),
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </span>
          </>
        )}
      </div>
      <p>{description}</p>
    </div>
  );
  const readOnly =
    blockedReason &&
    !offline &&
    (readOnlyNotice ?? (
      <CapabilityLine cause="read-only">{blockedReason}</CapabilityLine>
    ));
  const notices = (
    <>
      {" "}
      {!paneHeader && spaceBanner}
      {offline ? (
        <OfflineNotice onRetry={onRetry} />
      ) : (
        !paneHeader && !(panel && !phone) && <FrameOfflineNotice />
      )}
      {receipt && (
        <Notice tone="success" role="status">
          {receipt}
        </Notice>
      )}
      <VisuallyHidden role="status">
        {announcement
          ? t("web.files.fileView.downloading", {
              filename: `\u2068${announcement}\u2069`,
            })
          : ""}
      </VisuallyHidden>
      {copyTarget === copyState.target && (
        <>
          <VisuallyHidden role="status">
            {copyState.copied ? t("web.files.fileView.linkCopied") : ""}
          </VisuallyHidden>
          {copyState.fallback && (
            <ManualCopy
              key={copyState.generation}
              className={css.manualCopy}
              value={copyState.fallback}
              label={t("web.files.fileView.manualCopyLabel")}
            />
          )}
        </>
      )}
    </>
  );
  const newerVersion = !comparing &&
    opening &&
    newest &&
    newest.number > copy.number && (
      <div
        className={css.versionLine}
        data-staged={staged || undefined}
        data-phone={phone || undefined}
      >
        <p role="status">
          {staged
            ? t("web.files.stagedSheet.newerVersion")
            : t("web.files.fileView.newerVersion", { version: newest.number })}
        </p>
        <div className={css.versionAction}>
          <Link
            render={<button type="button" />}
            onClick={() => {
              change({ record: file.id, version: newest.number });
            }}
          >
            {staged
              ? t("web.files.stagedSheet.openLatest")
              : t("web.files.fileView.openVersion", {
                  version: newest.number,
                })}
          </Link>
        </div>
      </div>
    );
  const earlierNote = copy.verdict === "returned" && file.earlierNote && (
    <Notice className={css.previewNote}>{file.earlierNote}</Notice>
  );
  const storedFor = file.attached ? undefined : task?.sponsor;
  const storedByAgent = copy.author.agent || copy.author.harness;
  const storedBy = storedFor
    ? (copy.author.bareName ?? copy.author.name)
    : copy.author.name;
  const stagedExtension = fileExtension(file.filename);
  const isKeynote = stagedExtension === ".key";
  const stagedKindCode = isKeynote
    ? "slides"
    : (plainPreview?.kind ?? file.kindCode);
  const stagedKind = isKeynote ? (
    t("web.files.stagedSheet.kindKeynote")
  ) : stagedKindCode === "other" && stagedExtension ? (
    <bdi>{stagedExtension}</bdi>
  ) : (
    file.kind
  );
  const audioDuration =
    plainState === "audio"
      ? plainPreview?.preview?.facts.duration_ms
      : undefined;
  function unavailableReason() {
    const preview = plainPreview?.preview;
    switch (preview?.reason) {
      case "no_preview":
        return t("web.files.stagedSheet.noPreview");
      case "failed":
        return t("web.files.plainPreview.loadFailed");
      case "password_protected":
        return plainPreview?.kind === "archive"
          ? t("web.files.plainPreview.lockedArchive")
          : t("web.files.plainPreview.lockedFile");
      case "over_limit": {
        const sizes = plainPreview?.overLimit;
        return sizes
          ? t("web.files.plainPreview.overLimit", {
              size: format.decimalSize(
                roundPreviewSize(sizes.size, Math.ceil),
                "exact",
              ),
              limit: format.decimalSize(
                roundPreviewSize(sizes.limit, Math.floor),
                "exact",
              ),
            })
          : t("web.files.plainPreview.tooLarge");
      }
      default:
        if (preview?.reason && preview.detail) return preview.detail;
        return plainPreview?.fault || preview?.state === "failed"
          ? t("web.files.plainPreview.loadFailed")
          : t("web.files.stagedSheet.noPreview");
    }
  }
  const stagedReason = preparing ? (
    t("web.files.fileView.preparingTitle")
  ) : plainImageFailed ? (
    t("web.files.plainPreview.loadFailed")
  ) : audioDuration != null ? (
    <bdi dir="ltr">{formatDurationMs(audioDuration)}</bdi>
  ) : (
    unavailableReason()
  );
  const page = staged ? (
    <StagedSheet
      title={file.filename || file.title}
      phone={phone}
      panel={panel}
      headingLevel={headingLevel}
      back={phone ? phoneBack : !hideBack && desktopBack}
      toolbar={
        <div className={css.barActions}>
          {!phone && commentsAction}
          {more}
        </div>
      }
      banner={
        <>
          {readOnly}
          {notices}
          {newerVersion}
        </>
      }
      glyph={
        <Icon
          icon={
            stagedKindCode === "slides"
              ? Presentation
              : plainPreview
                ? previewKindIcon(plainPreview.kind)
                : FileIcon
          }
        />
      }
      meta={<span>{stagedKind}</span>}
      end={
        plainPreview?.preview?.reason === "over_limit" && plainPreview.overLimit
          ? format.decimalSize(
              roundPreviewSize(plainPreview.overLimit.size, Math.ceil),
              "exact",
            )
          : copy.size
      }
      facts={[
        {
          label: file.attached
            ? t("web.files.fileView.factAttachedBy")
            : t("web.files.stagedSheet.storedBy"),
          value: (
            <span className={sheetCss.byline}>
              {storedByAgent ? (
                <SheetAgentMark actor={copy.author} name={storedBy} />
              ) : (
                <Face name={storedBy} size="sm" />
              )}
              <span>
                <strong>
                  <bdi>
                    {personLabel(t, {
                      name: storedBy,
                      former: copy.author.former,
                    })}
                  </bdi>
                </strong>
                <span className={sheetCss.muted}>
                  {storedFor ? (
                    <>
                      {" "}
                      {t.rich("web.files.stagedSheet.storedFor", {
                        sponsor: personLabel(t, {
                          name: storedFor,
                          former: task?.sponsorFormer,
                        }),
                        date: keepTogether(copy.date),
                        v: (chunks) => <bdi>{chunks}</bdi>,
                      })}
                    </>
                  ) : (
                    t("web.files.stagedSheet.storedOn", {
                      date: keepTogether(copy.date),
                    })
                  )}
                </span>
              </span>
            </span>
          ),
        },
        {
          label: t("web.files.stagedSheet.secretCheck"),
          value:
            scanNotice ||
            (copy.scanned === false
              ? t("web.files.fileView.notScanned")
              : copy.scanned === true && t("web.files.stagedSheet.checked")),
        },
      ]}
      details={
        Boolean(sheetDetails) && (
          <>
            {detailsBody}
            {showVersions && (
              <section aria-label={versionsLabel}>{versionRows(false)}</section>
            )}
          </>
        )
      }
      detailsOpen={detailsOpen}
      onDetailsOpenChange={setDetailsOpen}
      primary={primary}
      secondary={!phone && reviewing && downloadButton}
    >
      {selectedWorkWarning && <Notice>{selectedWorkWarning}</Notice>}
      <p
        className={[sheetCss.well, sheetCss.emptyWell].join(" ")}
        role={preparing ? "status" : undefined}
      >
        {stagedReason}
      </p>
      {preparing && !plainPreview && onPreviewReady && (
        <Button
          className={css.previewRefresh}
          variant="secondary"
          size={phone ? "touch" : "sm"}
          onClick={() => {
            onPreviewReady(file);
          }}
        >
          {t("web.files.fileView.refreshPreview")}
        </Button>
      )}
      {descriptionBlock}
      {earlierNote}
    </StagedSheet>
  ) : (
    <article
      ref={rootRef}
      className={css.root}
      data-phone={phone || undefined}
      data-panel={panel || undefined}
      data-wide={wide || undefined}
      data-media={mediaTray || undefined}
      data-fill-tray={(opening && !isNoPreview && !comparing) || undefined}
      aria-labelledby={fileId}
    >
      <div className={css.inner}>
        {readOnly}
        {paneHeader ? (
          <div className={css.barRow}>
            <VisuallyHidden id={fileId}>{file.title}</VisuallyHidden>
            {scanNotice}
            <div className={css.barActions}>{more}</div>
          </div>
        ) : (
          <>
            {phoneHeader}
            {desktopBar}
          </>
        )}
        {notices}
        {scanNotice && !paneHeader && scanNotice}
        {newerVersion}
        {opening && selectedWorkWarning && (
          <Notice>{selectedWorkWarning}</Notice>
        )}
        <div className={css.layout} data-compare={comparing || undefined}>
          {comparing && address.compare && (
            <aside className={css.compareVersions} aria-label={versionsLabel}>
              {wide && (
                <>
                  <h2>{versionsLabel}</h2>
                  {versionRows(true)}
                  <Button
                    size="sm"
                    variant="secondary"
                    aria-expanded={pairPickerOpen}
                    onClick={() => {
                      setPairPickerOpen((open) => !open);
                    }}
                  >
                    {t("web.files.fileView.compareWith")}
                  </Button>
                </>
              )}
              {(!wide || pairPickerOpen) && (
                <FileComparisonControls
                  versions={versions}
                  pair={address.compare}
                  phone={phone}
                  onPair={(compare) => {
                    change({ record: file.id, compare });
                  }}
                />
              )}
            </aside>
          )}
          <div className={css.previewColumn}>
            {comparing && (renderedComparison || (phone && primary)) && (
              <div className={css.compareTools}>
                {renderedComparison && (
                  <Button
                    size={size}
                    variant="secondary"
                    aria-pressed={source}
                    onClick={() => {
                      setSource((shown) => !shown);
                    }}
                  >
                    {t("web.files.fileView.source")}
                  </Button>
                )}
                {phone && primary}
              </div>
            )}
            {opening &&
              !comparing &&
              !plainPreview &&
              file.text !== undefined &&
              (Boolean(file.hiddenRuns) || file.textCut) && (
                <Notice>
                  {file.hiddenRuns
                    ? `${t("web.files.fileView.hiddenRunsLeftOut", {
                        count: file.hiddenRuns,
                      })} `
                    : ""}
                  {file.textCut}
                </Notice>
              )}
            <section
              className={isNoPreview ? undefined : css.tray}
              data-media={mediaTray || undefined}
              data-file-pages={pageTray && mediaTray ? "" : undefined}
              aria-label={t("web.files.fileView.filePreviewLabel")}
            >
              {preview}
            </section>
            {descriptionBlock}
            {earlierNote}
            {panel && (
              <div className={css.folds}>
                {versionsList}
                <div ref={detailsRef}>
                  <FoldRow
                    open={detailsOpen}
                    onOpenChange={setDetailsOpen}
                    label={t("web.files.fileView.detailsLabel")}
                  >
                    {detailsBody}
                  </FoldRow>
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
      {phone &&
        !comparing &&
        primary &&
        (panel ? (
          <Dock>{primary}</Dock>
        ) : (
          <PhoneWorkspaceFooter>
            <Dock>{primary}</Dock>
          </PhoneWorkspaceFooter>
        ))}
    </article>
  );
  const deletedVersionPage =
    !opening && !file.removed ? (
      <div className={css.goneWrap} data-phone={phone || undefined}>
        <header className={css.goneHeader}>
          {phone ? (
            <>
              <IconButton
                icon={ArrowLeft}
                label={t("web.files.fileView.goBack")}
                onClick={onBack}
              />
              <h1 className={css.goneTitle} dir="auto">
                {file.title}
              </h1>
            </>
          ) : (
            <button type="button" className={css.goneBack} onClick={onBack}>
              <Icon icon={ArrowLeft} />
              <span>{file.title}</span>
            </button>
          )}
        </header>
        <div className={css.goneBody}>
          <GonePage
            headingLevel={phone ? 2 : headingLevel}
            title={t("web.files.fileView.goneVersionTitle", {
              version: copy.number,
            })}
            line={
              copy.tombstone ??
              (copy.deleted
                ? t.rich("web.files.tombstone.deletedRich", {
                    by: copy.deleted.by,
                    date: copy.deleted.date,
                    reason: copy.deleted.reason,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })
                : "")
            }
            action={
              newest ? (
                <Button
                  variant="primary"
                  size={phone ? "touch" : "lg"}
                  onClick={() => {
                    change({ record: file.id, version: newest.number });
                  }}
                >
                  {newest.date
                    ? t("web.files.fileView.goneOpenNewest", {
                        date: newest.date,
                      })
                    : t("web.files.fileView.goneOpenNewestVersion", {
                        version: newest.number,
                      })}
                </Button>
              ) : libraryHref ? (
                <Button
                  variant="primary"
                  size={phone ? "touch" : "lg"}
                  render={<a href={libraryHref} />}
                >
                  {t("web.files.fileView.goneBackToFiles")}
                </Button>
              ) : undefined
            }
            detailsLabel={t("web.files.fileView.deleteSeeDetails")}
            details={
              <FactList
                variant="detail"
                facts={[
                  {
                    label: t("web.files.fileView.deleteFactFile"),
                    value: file.filename,
                  },
                  {
                    label: t("web.files.fileView.deleteFactVersion"),
                    value: String(copy.number),
                  },
                ]}
              />
            }
          />
        </div>
      </div>
    ) : undefined;
  return (
    <>
      {deletedVersionPage ?? page}
      <SidePanel
        variant="record"
        className={css.filePanel}
        open={Boolean(sidePanel) && !linked && !dialog}
        onOpenChange={(open) => {
          if (!open) setSidePanel(undefined);
        }}
        label={sidePanel === "versions" ? versionsLabel : detailsLabel}
        recordHeader={{
          title: sidePanel === "versions" ? versionsLabel : detailsLabel,
          actions: sidePanel === "versions" ? compareAction : undefined,
        }}
        phoneActions={sidePanel === "versions" ? compareAction : undefined}
        returnFocus={panelOpener === "versions" ? versionsButton : fileMenu}
      >
        {sidePanel === "versions" ? (
          <section aria-label={versionsLabel}>{versionRows(false)}</section>
        ) : (
          detailsBody
        )}
      </SidePanel>
      <OverlayPresence
        selectionKey={
          commentRecord
            ? viewStateKey(commentRecord.namespaceId, commentRecord.recordId)
            : undefined
        }
        canShow={({ record }) =>
          record.namespaceId === commentRecord?.namespaceId &&
          record.recordId === commentRecord.recordId
        }
        selection={
          commentRecord && (dialog?.kind === "comments" || linked)
            ? {
                record: linked
                  ? commentRecord
                  : { ...commentRecord, linkedCommentId: undefined },
                linkKey: commentLinkKey,
              }
            : undefined
        }
      >
        {({ record, linkKey }, lifecycle) =>
          commentRecord && (
            <CommentsPanel
              {...lifecycle}
              layout="file"
              phone={phone}
              record={{
                ...commentRecord,
                linkedCommentId: record.linkedCommentId,
              }}
              onClose={() => {
                setDismissedCommentLink(linkKey);
                onDialog();
              }}
              finalFocus={() =>
                !phone && commentsButton.current
                  ? commentsButton.current
                  : fileMenu.current
              }
            />
          )
        }
      </OverlayPresence>
      {!retiredDialog &&
        (!dialog || dialogAllowed) &&
        ((opening && !inactive) ||
          canDelete ||
          Boolean(liveHref && dialog?.kind === "chapter")) && (
          <ConfirmDialogPresence
            key={viewStateKey(file.id, copy.number)}
            presentation={({ dialog }) =>
              phone && dialog.kind !== "chapter" && dialog.kind !== "correct"
                ? "sheet"
                : "dialog"
            }
            selection={
              dialog && dialogAllowed
                ? { dialog, file, copy, offerId: offeredDialog.offerId }
                : undefined
            }
          >
            {({ dialog, file, copy, offerId }, presence) => (
              <Confirmation
                key={offerId}
                dialog={dialog}
                file={file}
                copy={copy}
                presence={presence}
                phone={phone}
                spaceName={spaceName}
                deletePreview={deletePreview}
                onRetryPreview={
                  dialog.kind === "delete" && onPreviewDelete
                    ? () => {
                        onPreviewDelete(file, dialog.version, offerId);
                      }
                    : undefined
                }
                onClose={(reread) => {
                  onDialog(undefined, reread);
                }}
                onSubmit={(words) => {
                  if (
                    !presence.open ||
                    !dialogAllowed ||
                    offerId !== offeredDialog.offerId ||
                    dialog.kind === "chapter"
                  )
                    return;
                  submission.submit(() =>
                    onAction(file, { ...dialog }, words, {
                      ...offeredDialog.subject,
                    }),
                  );
                }}
                pending={submission.pending}
                outcome={submission.outcome}
                onRestore={() => {
                  if (
                    presence.open &&
                    dialogAllowed &&
                    offerId === offeredDialog.offerId
                  )
                    return onAction(file, dialog, "", offeredDialog.subject);
                }}
                restoreFocus={() => {
                  const origin = restoreOrigin.current;
                  restoreOrigin.current = null;
                  return origin?.isConnected ? origin : fileMenu.current;
                }}
                taskHref={taskHref}
                onNavigate={onNavigate}
              />
            )}
          </ConfirmDialogPresence>
        )}
    </>
  );
}
