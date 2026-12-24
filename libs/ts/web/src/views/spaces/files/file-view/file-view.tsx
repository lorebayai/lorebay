"use client";

import { useTranslations } from "#translator";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  allowedSourceHref,
  followRouteLink,
  routeIsVisible,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { copyText } from "../../../../shell/copy-text";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import {
  ConfirmDialogPresence,
  type ConfirmationPresence,
} from "../../../../shell/confirm-dialog-presence";
import { DiffView } from "@lorebay/ui/diff-view";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import { FoldRow } from "@lorebay/ui/fold-row";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import {
  PinIconButton,
  PinMoreSheet,
  type RecordPinControls,
  readerPin,
} from "@lorebay/ui/pin-button";
import {
  Paper,
  ink,
  type Block,
  type Doc,
  type Text,
} from "@lorebay/ui/result-reader";
import { ScanNotice } from "@lorebay/ui/scan-notice";
import {
  Agent,
  Dock,
  Dot,
  Face,
  Header,
  Modal,
  Row,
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
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  Copy,
  Download,
  Ellipsis,
  GitCompareArrows,
  FileX2,
  LoaderCircle,
} from "lucide-react";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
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
  FilePermissions,
  FileViewRecord,
} from "./file-record";
import css from "./file-view.module.css";

import { fileRoutes, fileSource, tombstoneWords } from "./file-record";
import { workState } from "./work-state";
import { LtrValue } from "@lorebay/ui/ltr-value";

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
  namespaceId?: string;
  allFilesHref?: string;
  tasksHref?: string;
  origin?: { label: string; onBack: () => void };
  hiddenInitially?: boolean;
  dialog?: FileDialog;
  fileComments?: { fileId: string; record: RecordComments };
  receipt?: string;
  onNavigate?: (href: string) => void;
  onAddress: (address: FileAddress, source?: "keyboard") => void;
  onDialog: (dialog?: FileDialog) => void;
  onRetry: () => void;
  onBack: () => void;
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
  onPreviewReady?: (file: FileViewRecord) => void;
}

export type FileActionSubject = Readonly<{
  namespace: string;
  spaceId: string;
  recordId: string;
  version: number;
}>;

type FileDialog = Readonly<{
  offerId: string;
  action: FileAction;
  subject: FileActionSubject;
}>;

function repeatsFileAction(kind: FileAction["kind"] | undefined) {
  return kind === "correct" || kind === "restore";
}

const verdictWords = {
  "to review": "To review",
  delivered: "Delivered",
  returned: "Returned",
  accepted: "Accepted",
  declined: "Declined",
} as const;

function backingChecks(file: FileViewRecord, copy?: FileCopy) {
  if (!copy || copy.restoredFrom !== undefined) return undefined;
  const ids = copy.checkIds;
  if (ids === undefined) return file.attached ? file.checks : undefined;
  return file.checks?.filter(({ id }) => ids.includes(id));
}

function Person({ name }: { name: string }) {
  return (
    <span className={css.identity}>
      <Face size="sm" name={name} />
      <span>{name}</span>
    </span>
  );
}

function Author({ actor }: { actor: FileActor }) {
  return actor.agent || actor.harness ? (
    <Agent {...actor} small label />
  ) : (
    <Person name={actor.name} />
  );
}

function reverseChanges(doc: Doc): Doc {
  const flip = (text: Text): Text =>
    typeof text === "string"
      ? text
      : text.map((run) =>
          typeof run === "string" ? run : { was: run.now, now: run.was },
        );
  const reverseBlock = (block: Block): Block => {
    switch (block.kind) {
      case "table":
        return { ...block, rows: block.rows.map((row) => row.map(flip)) };
      case "list":
        return { ...block, items: block.items.map(flip) };
      case "heading":
      case "title":
      case "button":
        return block;
      default:
        return { ...block, text: flip(block.text) };
    }
  };
  return { ...doc, pages: doc.pages.map((page) => page.map(reverseBlock)) };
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

function Confirmation({
  dialog,
  file,
  copy,
  phone,
  onClose,
  onSubmit,
  onNavigate,
  taskHref,
  pending,
  outcome,
  presence,
}: {
  dialog: FileAction;
  file: FileViewRecord;
  copy: FileCopy;
  phone: boolean;
  onClose: () => void;
  onSubmit: (words: string) => void;
  onNavigate?: (href: string) => void;
  taskHref?: string;
  pending: boolean;
  outcome?: FileActionResult;
  presence: ConfirmationPresence;
}) {
  const input = useId();
  const [words, setWords] = useState("");
  const size = phone ? "touch" : "lg";

  if (dialog.kind === "chapter" || dialog.kind === "correct") {
    const correcting = dialog.kind === "correct";
    return (
      <Modal
        phone={phone}
        scrollBody
        title={correcting ? "Correct description" : "Live view chapter"}
        onClose={onClose}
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
              Open {file.task.title}
            </Button>
          ) : correcting ? (
            <>
              <Button size={size} onClick={onClose}>
                Cancel
              </Button>
              <Button
                size={size}
                variant="primary"
                disabled={pending || !words.trim()}
                type="submit"
                form={input + "-form"}
              >
                Save description
              </Button>
            </>
          ) : (
            <Button size={size} onClick={onClose}>
              Done
            </Button>
          )
        }
      >
        {correcting && (
          <form
            id={input + "-form"}
            onSubmit={(event) => {
              event.preventDefault();
              if (!pending && words.trim()) onSubmit(words.trim());
            }}
          >
            <label htmlFor={input}>
              What should the description say?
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

  const removing = dialog.kind === "remove";
  const restoring = dialog.kind === "restore";
  const version = "version" in dialog ? dialog.version : copy.number;
  const versionRecord = file.versions.find(({ number }) => number === version);
  if (dialog.kind === "delete") {
    return (
      <ConfirmDialog
        {...presence}
        presentation={phone ? "sheet" : "dialog"}
        tone="danger"
        variant="required-reason"
        title={`Delete file v${String(version)}?`}
        description="This permanently deletes this version’s contents. Any findings that link to it stay."
        confirmLabel="Delete version"
        cancelLabel="Keep version"
        blockedLabel="Add a reason to delete"
        reasonFilled={Boolean(words.trim())}
        confirmDisabled={pending}
        reason={
          <form
            onSubmit={(event) => {
              event.preventDefault();
              if (!pending && words.trim()) onSubmit(words.trim());
            }}
          >
            <label htmlFor={input}>
              Reason
              <Textarea
                id={input}
                rows={1}
                required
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
                value={words}
                onChange={(event) => {
                  setWords(event.target.value);
                }}
              />
            </label>
          </form>
        }
        consequences={
          <ul className={css.deleteFacts}>
            {versionRecord?.result && file.task && (
              <li>
                Result {versionRecord.result} of <bdi>{file.task.title}</bdi>
              </li>
            )}
            {backingChecks(file, versionRecord)?.map(({ id, title }) => (
              <li key={id}>{title}</li>
            ))}
            {file.pins
              ?.filter((pin) => pin.version === version)
              .map((pin) => (
                <li key={pin.place}>
                  Removes the pin from {pin.place} · pinned by {pin.by}
                </li>
              ))}
          </ul>
        }
        onConfirm={() => {
          onSubmit(words.trim());
        }}
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
      >
        <OutcomeLine outcome={outcome} />
      </ConfirmDialog>
    );
  }
  return (
    <ConfirmDialog
      {...presence}
      presentation={phone ? "sheet" : "dialog"}
      title={
        removing
          ? "Remove this attachment?"
          : restoring
            ? `Restore file v${String(version)}?`
            : `Delete file v${String(version)}?`
      }
      description={
        removing ? (
          `The finding stays on “${file.checks?.[0]?.title ?? "this check"}”. Its evidence link will say that the attachment was removed.`
        ) : restoring ? (
          "Restore a copy as the latest version. The earlier version stays in the trail."
        ) : (
          <>
            <LtrValue>{file.filename}</LtrValue> · file{" "}
            <LtrValue>v{version}</LtrValue> · <LtrValue>{copy.size}</LtrValue>
          </>
        )
      }
      tone={restoring ? "default" : "danger"}
      confirmLabel={
        removing
          ? "Remove attachment"
          : restoring
            ? "Restore version"
            : "Delete version"
      }
      cancelLabel={
        removing ? "Keep attachment" : restoring ? "Cancel" : "Keep version"
      }
      confirmDisabled={pending || (!removing && !restoring && !words.trim())}
      onConfirm={() => {
        onSubmit(words.trim());
      }}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <OutcomeLine outcome={outcome} />
    </ConfirmDialog>
  );
}

export function FileView(props: FileViewProps) {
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
    target.namespace === scope.namespace &&
    target.spaceId === scope.spaceId &&
    target.recordId === record?.id &&
    target.version === requestedVersion;
  const inheritedOperations = useContext(FileOperations);
  const operations = useFileOperations();
  const fileOperations = inheritedOperations ?? operations;
  const { retireOffer, retiredOffers } = fileOperations;
  const offerKey =
    offer &&
    viewStateKey(
      offer.subject.namespace,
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
      backLabel="Back to Spaces"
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
        title="Couldn’t load the file"
        line="Try again in a moment."
        action={{ label: "Try again", onClick: onRetry }}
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
        key={sceneScopeKey(scope, address.record)}
        {...scope}
        files={props.files.filter((file) => fileSource(scope, file.href))}
        dialog={dialog}
        retiredDialog={Boolean(props.dialog && !dialog)}
        operations={fileOperations}
      />
    </FileOperations.Provider>
  );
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
  copyHref,
  onAction,
  pinFor,
  onReportLink,
  onPreviewReady,
}: Omit<FileViewProps, "dialog"> & {
  webBase: string;
  dialog?: FileDialog;
  retiredDialog: boolean;
  operations: ReturnType<typeof useFileOperations>;
}) {
  const t = useTranslations();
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
    message?: string;
  }>({ generation: 0 });
  const activeView = useContext(FileViewActivity);
  const [source, setSource] = useState(false);
  const [hidden, setHidden] = useState(!!hiddenInitially);
  const [sideBySide, setSideBySide] = useState(false);
  const [flipped, setFlipped] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const fileId = useId();
  const fileMenu = useRef<HTMLButtonElement>(null);
  const withPinOrigin = usePinUndoOrigin(fileMenu);
  const [dismissedCommentLink, setDismissedCommentLink] = useState<string>();
  const at = files.findIndex(({ id }) => id === address.record);
  const file = files[at];
  const versions =
    file?.versions.filter(({ deleted, tombstone }) => !deleted && !tombstone) ??
    [];
  const first =
    previews && address.compare
      ? versions.find(({ number }) => number === address.compare?.[0])
      : undefined;
  const last =
    previews && address.compare
      ? versions.find(({ number }) => number === address.compare?.[1])
      : undefined;
  const comparing = !!first && !!last && first.number !== last.number;
  const copy = address.compare
    ? comparing
      ? last
      : undefined
    : address.version === undefined
      ? file?.versions[0]
      : file?.versions.find(({ number }) => number === address.version);
  const opening = Boolean(file && !file.removed && copy && !copy.deleted);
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
    opening && !offline && canWrite && canLead && permissions.delete;
  const newest = versions[0];
  const libraryHref = routeHref(allFilesHref, "files");
  const liveHref = liveView
    ? routeHref(file?.live?.href, ["goal_live", "task_live"])
    : undefined;
  const dialogAllowed =
    dialog &&
    (dialog.kind === "chapter"
      ? Boolean(liveHref)
      : dialog.kind === "delete"
        ? canDelete && dialog.version === copy?.number
        : file &&
          copy &&
          opening &&
          !inactive &&
          ((dialog.kind === "restore" &&
            canLead &&
            permissions.restore &&
            dialog.version === copy.number &&
            copy.number !== newest?.number) ||
            (dialog.kind === "remove" && permissions.remove && file.attached) ||
            (dialog.kind === "correct" &&
              permissions.correct &&
              !file.attached)));
  const fileOperationKey = (kind?: FileAction["kind"]) =>
    viewStateKey(
      "file",
      namespace,
      spaceId,
      address.record,
      copy?.number,
      kind,
    );
  const operationKey = fileOperationKey(dialog?.kind);
  const repeatOfferId =
    dialogAllowed && !link && repeatsFileAction(dialog.kind)
      ? offeredDialog.offerId
      : undefined;
  const { admitRepeatOffer } = operations;
  useLayoutEffect(() => {
    if (repeatOfferId !== undefined)
      admitRepeatOffer(operationKey, repeatOfferId);
  }, [admitRepeatOffer, operationKey, repeatOfferId]);
  const reviewing =
    !inactive &&
    (copy?.verdict === "to review" || copy?.verdict === "delivered") &&
    permissions.review &&
    Boolean(reviewAddress);
  const size = phone ? "touch" : "lg";

  function change(next: FileAddress, source?: "keyboard") {
    setFlipped(false);
    setSideBySide(false);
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
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      (event.target instanceof Element &&
        event.target.closest(
          'input, textarea, [role="dialog"], [role="menu"], [role="listbox"], [contenteditable="true"]',
        ))
    )
      return;
    if (
      comparing &&
      first.picture &&
      last.picture &&
      event.key.toLowerCase() === "f"
    ) {
      event.preventDefault();
      setFlipped((value) => !value);
    } else if (event.key === "ArrowUp" && at > 0) {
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
        hideTitle={paneHeader}
        hideBack={hideBack}
        panel={panel}
        spaceBanner={spaceBanner}
        fileContext={
          file &&
          copy && {
            metadata: [
              file.filename &&
              file.filename.trim() !== link.title.trim() &&
              file.filename.trim() !== link.host.trim()
                ? file.filename
                : undefined,
              showVersions ? `File v${String(copy.number)}` : undefined,
              copy.verdict,
              workState(copy.state),
            ]
              .filter(Boolean)
              .join(" · "),
            backLabel: origin?.label ?? (libraryHref ? "All files" : undefined),
            preview: previews ? copy.preview : undefined,
            onBack: origin?.onBack ?? onBack,
            role: file.role,
            goal: file.goal,
            versions: showVersions
              ? file.versions.map((version) => ({
                  number: version.number,
                  label: version.deleted
                    ? tombstoneWords(version.deleted)
                    : `File v${String(version.number)} · ${version.date}`,
                  onOpen: () => {
                    change({ record: file.id, version: version.number });
                  },
                }))
              : [],
          }
        }
        viewer={viewer}
        phone={phone}
        offline={offline}
        mayReport={mayReportLink && !offline && !blockedReason}
        onReport={onReportLink}
        onNavigate={onNavigate}
        onRetry={onRetry}
      />
    );
  if (!file || !copy)
    return (
      <AddressStateView
        state="unknown"
        phone={phone}
        headingLevel={headingLevel}
        backLabel="Back to Spaces"
        onBack={onBack}
      />
    );

  const { task, goal, related } = file;
  const doc = previews ? file.document : undefined;
  const taskHref = routeHref(task?.href, ["task", "task_link"]);
  const goalHref = routeHref(goal?.href, ["goal", "goal_link"]);
  const relatedHref = routeHref(related?.href);
  const subject = {
    namespace,
    spaceId,
    recordId: file.id,
    version: copy.number,
  };
  const submission = operations.operation(operationKey, repeatOfferId);
  function offer(action: FileAction) {
    const offerId = crypto.randomUUID();
    if (repeatsFileAction(action.kind))
      admitRepeatOffer(fileOperationKey(action.kind), offerId);
    onDialog({ offerId, action, subject });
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
          recordId: file.href,
          recordLabel: `the file ${file.title}`,
          comments: file.comments ?? [],
          viewerId: viewer,
          onRetry,
          ...attachedComments,
          outcomes:
            attachedComments?.outcomes ??
            operations.commentOutcomes.get(commentThread),
          status: offline ? "offline" : (attachedComments?.status ?? "ready"),
          readOnlyReason:
            (!opening
              ? "This file is read-only. You can read along."
              : undefined) ??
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
  const facts: Fact[] = [
    {
      label: "Kind",
      value: file.kind,
      detail: file.detail && keepTogether(file.detail),
    },
    ...(copy.size
      ? [
          {
            label: "Size",
            value: keepTogether(copy.size),
            detail: copy.size === "Stored" ? undefined : "Stored",
          },
        ]
      : []),
    ...(file.role ? [{ label: "Role", value: file.role }] : []),
    {
      label: file.attached ? "Attached by" : "Made by",
      value: <Author actor={copy.author} />,
      detail: keepTogether(copy.date),
    },
    ...(task?.sponsor && !file.attached
      ? [{ label: "For", value: <Person name={task.sponsor} /> }]
      : []),
    ...(task
      ? [
          {
            label: "Task",
            value: asLink(taskHref, task.title),
            detail: task.key,
          },
        ]
      : []),
    ...(goal
      ? [
          {
            label: "Goal",
            value: asLink(goalHref, goal.title),
          },
        ]
      : []),
    ...(related
      ? [
          {
            label: "Related",
            value: asLink(relatedHref, related.title),
          },
        ]
      : []),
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
        ? { href: proofHref, label: "See the proof" }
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
                action: "Checked",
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
  const rail = (
    <>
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
      {showVersions && (
        <section className={css.versions} aria-label="Versions">
          <div className={css.sectionHead}>
            <h2>
              Versions <span>{file.versions.length}</span>
            </h2>
            {canCompare && previews && !comparing && versions.length >= 2 && (
              <Button
                size={size}
                variant="ghost"
                leadingIcon={GitCompareArrows}
                onClick={openCompare}
              >
                {phone
                  ? "Compare"
                  : `Compare v${String(versions[1]?.number)} and v${String(versions[0]?.number)}`}
              </Button>
            )}
          </div>
          <RowGroup>
            {file.versions.map((version) => (
              <Row
                key={version.number}
                leading={null}
                href={routeHref(version.href, "file")}
                title={
                  version.deleted
                    ? `File v${String(version.number)} deleted`
                    : `File v${String(version.number)}${version.result ? ` · in result ${String(version.result)}, ${version.verdict ?? ""}` : version.state ? ` · ${workState(version.state) ?? version.state}` : ""}`
                }
                reason={
                  <span className={css.versionFacts}>
                    {version.tombstone ? (
                      <span>{version.tombstone}</span>
                    ) : version.deleted ? (
                      <span>{tombstoneWords(version.deleted)}</span>
                    ) : (
                      <>
                        <Author actor={version.author} />
                        <span>
                          <LtrValue>{keepTogether(version.date)}</LtrValue>
                        </span>
                        <span>
                          <LtrValue>{keepTogether(version.size)}</LtrValue>
                        </span>
                        {version.scanned === false && (
                          <span>Not scanned for secrets</span>
                        )}
                        {version.restoredFrom && (
                          <span>Restored from v{version.restoredFrom}</span>
                        )}
                      </>
                    )}
                  </span>
                }
                selected={!comparing && copy.number === version.number}
                onOpen={() => {
                  change({ record: file.id, version: version.number });
                }}
              />
            ))}
          </RowGroup>
          {file.correctedDescription && originalDescription && (
            <FoldRow label="Original description" variant="inline">
              <p>
                <strong>Description by {original.name}</strong> ·{" "}
                {originalDescription}
              </p>
            </FoldRow>
          )}
        </section>
      )}
      {pinned && (
        <p className={css.note} data-in-header={!phone && pin ? "" : undefined}>
          Pinned to {pinned.place} by {pinned.by} · File v{copy.number}
        </p>
      )}
      {(showVersions ||
        Boolean(checks?.length) ||
        Boolean(liveHref && file.live)) && (
        <section className={css.evidence} aria-label="What it backs">
          <div className={css.sectionHead}>
            <h2>What it backs</h2>
          </div>
          {checks?.length ? (
            <Evidence
              checks={checks}
              title={goal?.title ?? "Goal checks"}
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
            <p>No checks link to this file.</p>
          )}
          {opening &&
            verifiedChecks.length > 0 &&
            !copy.restoredFrom &&
            copy.basis > 1 && (
              <FoldRow
                label={`Verified items (${String(verifiedChecks.filter(({ state }) => state === "passed").length)} of ${String(verifiedChecks.length)} checked)`}
                variant="inline"
              >
                <Evidence
                  checks={verifiedChecks}
                  title={task?.title ?? "Verified items"}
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
              Live view chapter
            </Link>
          )}
        </section>
      )}
    </>
  );

  const download = () => {
    onDownload?.(file, copy);
    setAnnouncement(`Downloading ${file.filename}`);
  };
  const primary = opening && (reviewing || onDownload) && (
    <Button
      size={phone ? "page-action" : size}
      variant="primary"
      leadingIcon={reviewing ? undefined : Download}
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
      onClick={reviewing ? undefined : download}
    >
      {reviewing ? "Open review" : "Download"}
    </Button>
  );
  const sourceText = (revision: FileCopy) => revision.source ?? "";
  const comparingImages = first?.picture && last?.picture;
  let preview: ReactNode;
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
  const noPreview = previewMoment(
    "No preview",
    `${file.kind} (${extension ?? file.detail ?? file.filename}, ${copy.size}). No preview for this kind.`,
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

  const textDir =
    file.kind === "Code" || file.kind === "JSON" || file.kind === "CSV"
      ? "ltr"
      : "auto";
  const textPreview = (text: string) => (
    <div className={css.sourceText}>
      <pre dir={textDir}>{text}</pre>
    </div>
  );

  if (!opening) {
    preview = previewMoment(
      file.removed
        ? "Attachment removed"
        : `File v${String(copy.number)} deleted`,
      copy.deleted
        ? tombstoneWords(copy.deleted)
        : "The check and its history are still available.",
    );
  } else if (!previews) {
    preview =
      file.text !== undefined ? (
        textPreview(file.text)
      ) : (
        <div
          className={[css.previewMoment, css.previewUnsupported]
            .filter(Boolean)
            .join(" ")}
        >
          <CapabilityLine cause="unsupported">
            This Lorebay server doesn't support file previews.
          </CapabilityLine>
        </div>
      );
  } else if (file.preview === "preparing") {
    preview = previewMoment(
      "Preparing preview",
      "Download works now.",
      onPreviewReady && (
        <Button
          variant="secondary"
          size={size}
          onClick={() => {
            onPreviewReady(file);
          }}
        >
          Refresh preview
        </Button>
      ),
      true,
    );
  } else if (file.preview === "unsupported") {
    preview = noPreview;
  } else if (comparing && comparingImages)
    preview = sideBySide ? (
      <div className={css.picturePair}>
        {[first, last].map((version) => (
          <figure key={version.number}>
            {version.picture && (
              <Picture
                picture={version.picture}
                label={pictureLabel(version.picture)}
              />
            )}
            <figcaption>File v{version.number}</figcaption>
          </figure>
        ))}
      </div>
    ) : (
      <Picture
        picture={(flipped ? first.picture : last.picture) ?? comparingImages}
        label={pictureLabel(
          (flipped ? first.picture : last.picture) ?? comparingImages,
        )}
      />
    );
  else if (comparing && source)
    preview = (
      <div className={css.sourcePair}>
        {[first, last].map((version) => (
          <section key={version.number}>
            <h2>File v{version.number}</h2>
            <pre dir={textDir}>{sourceText(version)}</pre>
          </section>
        ))}
      </div>
    );
  else if (comparing && doc)
    preview = (
      <Paper
        className={css.paper}
        doc={first.basis > last.basis ? reverseChanges(doc) : doc}
        version={last.basis}
        folded={first.basis !== last.basis}
      />
    );
  else if (comparing && first.source !== undefined && last.source !== undefined)
    preview = (
      <DiffView
        path={file.filename}
        title={file.title}
        surface="embedded"
        header="legend"
        changes={[
          {
            byline: null,
            body: { before: sourceText(first), after: sourceText(last) },
          },
        ]}
      />
    );
  else if (comparing)
    preview = previewMoment(
      "No preview",
      "This version pair has no rendered comparison.",
    );
  else if (source)
    preview = (
      <div className={css.sourceText}>
        <pre dir={textDir}>{sourceText(copy)}</pre>
      </div>
    );
  else if (copy.picture)
    preview = (
      <Picture picture={copy.picture} label={pictureLabel(copy.picture)} />
    );
  else if (copy.preview)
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
              <h3>Hidden text</h3>
              <blockquote>{file.hiddenText}</blockquote>
            </div>
          )
        }
      />
    );
  else if (file.text !== undefined) preview = textPreview(file.text);
  else preview = noPreview;

  const taskBackHref = routeHref(tasksHref, "tasks") ?? taskHref;
  const backHref =
    !comparing && !origin ? (libraryHref ?? taskBackHref) : undefined;
  const back = comparing
    ? () => {
        change({ record: file.id, version: newest?.number });
      }
    : (origin?.onBack ?? onBack);
  const moreTrigger = (
    <IconButton
      className={css.phoneControl}
      icon={Ellipsis}
      label="More file actions"
      ref={fileMenu}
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
    const finish = (message: string, fallback?: string) => {
      setCopyState((current) =>
        current.target === copyTarget && current.attempt === attempt
          ? {
              target: copyTarget,
              generation: current.generation,
              message,
              fallback,
            }
          : current,
      );
    };
    void copyText(url.href).then(
      () => {
        finish("Link copied");
      },
      () => {
        finish("", url.href);
      },
    );
  }
  type FileMenuAction = { label: string; run: () => void; disabled?: boolean };
  const previewActions: FileMenuAction[] = [];
  if (opening && reviewing && onDownload)
    previewActions.push({ label: "Download", run: download });
  if (previews && opening && !file.preview && doc) {
    const label = comparing ? "Rendered difference" : "Rendered preview";
    previewActions.push({
      label: source ? label : "Source",
      run: () => {
        setSource((shown) => !shown);
      },
    });
  }
  if (previews && opening && !file.preview && file.hiddenText && !source) {
    previewActions.push({
      label: hidden ? "Hide hidden text" : "Show hidden text (1 HTML comment)",
      run: () => {
        setHidden((shown) => !shown);
      },
    });
  }
  const fileActions: FileMenuAction[] = [];
  if (commentRecord)
    fileActions.push({
      label: commentCount(commentRecord)
        ? commentLauncher(t, commentRecord)
        : "Comments",
      run: () => {
        offer({ kind: "comments" });
      },
    });
  if (
    opening &&
    !inactive &&
    canLead &&
    permissions.restore &&
    copy.number !== newest?.number
  )
    fileActions.push({
      label: `Restore v${String(copy.number)}…`,
      run: () => {
        offer({ kind: "restore", version: copy.number });
      },
    });
  if (canDelete)
    fileActions.push({
      label: `Delete v${String(copy.number)}…`,
      run: () => {
        offer({ kind: "delete", version: copy.number });
      },
    });
  if (opening && !inactive) {
    if (permissions.remove && file.attached)
      fileActions.push({
        label: "Remove attachment…",
        disabled: inactive,
        run: () => {
          offer({ kind: "remove" });
        },
      });
    if (permissions.correct && !file.attached)
      fileActions.push({
        label: "Correct description…",
        disabled: inactive,
        run: () => {
          offer({ kind: "correct" });
        },
      });
  }
  const scanNotice = file.scanReason && opening && (
    <ScanNotice
      variant="header"
      presentation={phone ? "sheet" : "popover"}
      reason={file.scanReason}
    />
  );
  const changePin = pinMore?.onTargetChange;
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
      actions={
        <>
          <PhoneSheetAction icon={Copy} onClick={copyLink}>
            Copy link
          </PhoneSheetAction>
          {[...previewActions, ...fileActions].map(
            ({ label, run, disabled }) => (
              <PhoneSheetAction key={label} disabled={disabled} onClick={run}>
                {label}
              </PhoneSheetAction>
            ),
          )}
        </>
      }
    />
  ) : (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger render={moreTrigger} />
      <MenuContent aria-label="File actions">
        {[
          ...previewActions,
          { label: "Copy link", run: copyLink },
          ...fileActions,
        ].map(({ label, run, disabled }) => (
          <MenuItem key={label} disabled={disabled} onSelect={run}>
            {label}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
  return (
    <article
      className={css.root}
      data-phone={phone || undefined}
      data-panel={panel || undefined}
      aria-labelledby={fileId}
    >
      {blockedReason &&
        !offline &&
        (readOnlyNotice ?? (
          <CapabilityLine cause="read-only">{blockedReason}</CapabilityLine>
        ))}
      {paneHeader ? (
        <>
          <VisuallyHidden id={fileId}>{file.title}</VisuallyHidden>
          {scanNotice}
        </>
      ) : (
        <Header
          reflowTitle={phone}
          headingLevel={headingLevel}
          title={<span id={fileId}>{file.title}</span>}
          actions={!phone && pin ? <PinIconButton {...pin} /> : undefined}
          menu={more}
          detail={(() => {
            const distinctFilename =
              file.filename && file.filename.trim() !== file.title.trim()
                ? file.filename
                : undefined;
            const showVerdict = !comparing && opening && copy.verdict;
            const showLegend = comparing && doc && !source;
            if (
              !distinctFilename &&
              !comparing &&
              !showVersions &&
              !showVerdict &&
              !scanNotice &&
              !showLegend
            ) {
              return undefined;
            }
            return (
              <span className={css.fileDetails}>
                {distinctFilename && (
                  <span className={css.filename}>{distinctFilename}</span>
                )}
                {(comparing || showVersions) && (
                  <span className={css.version}>
                    {comparing
                      ? `Compare v${String(first.number)} and v${String(last.number)}`
                      : `File v${String(copy.number)}`}
                  </span>
                )}
                {showVerdict && copy.verdict && (
                  <Dot
                    word={verdictWords[copy.verdict]}
                    tone={copy.verdict === "to review" ? "attention" : "quiet"}
                  />
                )}
                {showVersions && !comparing && copy.state && (
                  <Dot word={workState(copy.state) ?? copy.state} />
                )}
                {scanNotice}
                {showLegend && (
                  <span
                    className={[ink, css.compareLegend]
                      .filter(Boolean)
                      .join(" ")}
                    aria-label="Difference key"
                  >
                    <ins>Added</ins> <del>Removed</del>
                  </span>
                )}
              </span>
            );
          })()}
        />
      )}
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
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      {copyTarget === copyState.target && (
        <>
          <VisuallyHidden role="status">{copyState.message}</VisuallyHidden>
          {copyState.fallback && (
            <ManualCopy
              key={copyState.generation}
              className={css.manualCopy}
              value={copyState.fallback}
              label="File link to copy by hand"
            />
          )}
        </>
      )}
      {!comparing && opening && newest && newest.number > copy.number && (
        <div className={css.versionLine}>
          <p role="status">Version {newest.number} is newer</p>
          <div className={css.versionAction}>
            <Link
              render={<button type="button" />}
              onClick={() => {
                change({ record: file.id, version: newest.number });
              }}
            >
              Open version {newest.number}
            </Link>
          </div>
        </div>
      )}
      <div className={css.toolbar}>
        {(!hideBack || comparing) && (
          <Button
            className={css.back}
            size={size}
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
            {comparing
              ? "Back to file"
              : (origin?.label ??
                (libraryHref
                  ? "All files"
                  : taskBackHref
                    ? "Back to Tasks"
                    : "Go back"))}
          </Button>
        )}
        <div className={css.toolActions}>
          <span className={css.steppers}>
            <IconButton
              className={css.phoneControl}
              label="Previous file"
              icon={ArrowUp}
              disabled={at <= 0}
              onClick={() => {
                move(-1);
              }}
            />
            <IconButton
              className={css.phoneControl}
              label="Next file"
              icon={ArrowDown}
              disabled={at >= files.length - 1}
              onClick={() => {
                move(1);
              }}
            />
          </span>
          {!phone && primary}
          {paneHeader && more}
        </div>
      </div>
      {comparing && comparingImages && (
        <div className={css.compareTools}>
          <Button
            size={size}
            aria-pressed={!sideBySide}
            onClick={() => {
              setSideBySide(false);
              setFlipped((value) => !value);
            }}
          >
            Flip
          </Button>
          <Button
            size={size}
            aria-pressed={sideBySide}
            onClick={() => {
              setSideBySide(!sideBySide);
            }}
          >
            Side by side
          </Button>
          <span className={css.pictureLegend} aria-live="polite">
            {sideBySide
              ? "Both versions"
              : `Showing v${String(flipped ? first.number : last.number)}`}
          </span>
        </div>
      )}
      <div className={css.layout}>
        <div className={css.previewColumn}>
          {opening &&
            file.text !== undefined &&
            (Boolean(file.hiddenRuns) || file.textCut) && (
              <Notice>
                {Boolean(file.hiddenRuns) &&
                  `${String(file.hiddenRuns)} hidden ${file.hiddenRuns === 1 ? "run" : "runs"} left out. `}
                {file.textCut}
              </Notice>
            )}
          <section className={css.preview} aria-label="File preview">
            {preview}
          </section>
          {opening && description && (
            <div className={css.description}>
              <div className={css.descriptionByline}>
                {file.correctedDescription ? (
                  <>
                    <Face name={file.correctedDescription.by} size="sm" />
                    <span>Description by {file.correctedDescription.by},</span>
                    {original.agent || original.harness ? (
                      <Agent {...original} small label prefix="correcting" />
                    ) : (
                      <span>correcting {original.name}</span>
                    )}
                  </>
                ) : copy.author.agent || copy.author.harness ? (
                  <Agent {...copy.author} small label prefix="Description by" />
                ) : (
                  <>
                    <Face size="sm" name={copy.author.name} />
                    <span>Description by {copy.author.name}</span>
                  </>
                )}
              </div>
              <p>{description}</p>
            </div>
          )}
          {copy.verdict === "returned" && file.earlierNote && (
            <Notice>{file.earlierNote}</Notice>
          )}
          {phone && <div className={css.mobileRail}>{rail}</div>}
        </div>
        {!phone && (
          <aside className={css.rail} aria-label="File details">
            {rail}
          </aside>
        )}
      </div>
      {phone && primary && <Dock>{primary}</Dock>}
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
              finalFocus={() => fileMenu.current}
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
                onClose={() => {
                  onDialog();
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
                    onAction(file, { ...dialog }, words, { ...subject }),
                  );
                }}
                pending={submission.pending}
                outcome={submission.outcome}
                taskHref={taskHref}
                onNavigate={onNavigate}
              />
            )}
          </ConfirmDialogPresence>
        )}
    </article>
  );
}
