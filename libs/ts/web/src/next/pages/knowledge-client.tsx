"use client";

import {
  entryTakeBackDecisionId,
  entryTakeBackOutcomeId,
  useDecisionOutcomes,
} from "./request-held";

import { useProposalNotMe } from "./proposal-not-me";
import { commentRecordTarget } from "../../api/comments";
import type { WritesClosed } from "../../api/space-settings";
import { useLocale, useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import Link from "next/link";
import { notFound, useRouter, useSearchParams } from "next/navigation";
import { OpenedSignal, Opening } from "../../shell/opening";
import {
  forgetRecentVisits,
  ForgetRecentVisit,
  RecentVisit,
} from "../../shell/recent-visits";
import {
  cloneElement,
  startTransition,
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type Dispatch,
  type ReactElement,
  type ReactNode,
  type SetStateAction,
} from "react";

import { Button } from "@lorebay/ui/button";
import { DatePicker } from "@lorebay/ui/date-picker";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "@lorebay/ui/dialog";
import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { Banner } from "@lorebay/ui/banner";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link as UiLink } from "@lorebay/ui/link";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { readFirstKey } from "@lorebay/ui/read-first";
import { History, X } from "lucide-react";

import { routePath, type RouteId } from "../../routes";
import type { ResolvedKnowledge } from "../../server/knowledge";
import type { RecordPinState } from "../../server/record-pin-read";
import type { KnowledgeHealthSummary } from "../../server/knowledge-health";
import { knowledgeAddress } from "../../views/spaces/knowledge/health/health-model";
import type { InlineUploadState } from "../../views/spaces/tasks/task-page/add-file";
import type {
  KnowledgeReviewData,
  readWayToChange,
} from "../../server/knowledge-review";
import {
  isBrowserOffline,
  isDroppedConnection,
  newIdempotencyKey,
  draftSignedOutKey,
  refusalText,
  thrownWrite,
} from "../../shell/action-result";
import {
  clearBackTarget,
  leaveBackStep,
  useBackStep,
} from "../../shell/back-step";
import { ConfirmDialogPresence } from "../../shell/confirm-dialog-presence";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { copyText } from "../../shell/copy-text";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import { isReleased } from "../../capabilities";
import { useKnowledgeSearch } from "./use-knowledge-search";
import { FrameOfflineRetry } from "../../shell/offline-retry";
import { OfflineNotice } from "../../shell/state-view";
import {
  allowedRouteHref,
  basedRouteHref,
  connectToolAddress,
  followRouteLink,
  viewStateKey,
  type RouteNavigation,
} from "../../shell/route-navigation";
import type { GoalDecisionResult } from "../../views/spaces/goals/confirm-achieved/confirm-achieved-view";
import type { PersonalContextAccess } from "../../views/spaces/knowledge/personal-context/personal-context-model";
import {
  HoldMove,
  RegisterLeaveGuard,
  WatchLiveSpace,
} from "../layouts/moved-address";
import { useSpacePanelKept } from "../layouts/space-panel";
import {
  attachmentKey,
  customFolderPathSegments,
  draftChanges,
  ontoSavedFiles,
  hasDraftChanges,
  sameFolderPaths,
  rebaseDraft,
  removeInterruption,
  removeTargetMatches,
  resolveKeptKnowledge,
  ruleImpact,
  slugifyKnowledgeSegment,
  type Draft,
  type EntryParts,
  type RemoveTarget,
} from "../../views/spaces/knowledge/editor/entry-draft";
import {
  EditorWaitingBand,
  EntryConfirmation,
  EntryEditorActions,
  EntryEditorPage,
  EntryHistory,
  EntryRemovalNotice,
  type EntryDialog,
  type EntryHistoryDialog,
} from "../../views/spaces/knowledge/editor/entry-workflow";
import {
  TakeBackDialog,
  useNotMeMessages,
} from "../../views/spaces/requests/take-back-dialog";
import {
  KnowledgeView,
  type KnowledgeFocusStore,
} from "../../views/spaces/knowledge/library/knowledge-view";
import {
  displayCalendarDate,
  entriesIn,
  folderPathLabel,
  knowledgeFolderOptions,
  knowledgeHref,
  knowledgeBacklinks,
  knowledgeLinks,
  levelsAt,
  type Folder,
  type KnowledgeOrder,
  type Location,
} from "../../views/spaces/knowledge/library/model";
import { FocusedReview } from "../../views/spaces/knowledge/review/focused-review";
import { previewLibrary } from "../../views/spaces/knowledge/review/review-preview";
import { ruleImpact as proposalRuleImpact } from "../../views/spaces/knowledge/review/rule-confirmation";
import {
  changeRevision,
  knowledgeRootName,
  type Decision,
  type Decisions,
  type ReviewChange,
  type ReviewContext,
  type ReviewProposal,
} from "../../views/spaces/knowledge/review/review-model";
import {
  ReviewView,
  type ReviewSelection,
} from "../../views/spaces/knowledge/review/review-view";
import {
  KeptDraftOwner,
  readKeptDraft,
  useForgetKeptDraft,
  useKeptDraft,
} from "../../shell/kept-draft";
import {
  approveProposalAction,
  checkDraftVersionAction,
  declineProposalAction,
  dismissProposalAction,
  eraseEntryAction,
  eraseProposalAction,
  eraseVersionAction,
  type EraseKnowledgePreview,
  withdrawProposalAction,
  editEntryAction,
  moveEntryAction,
  reportEntryFileAction,
  notMeKnowledgeAction,
  removeEntryAction,
  restoreEntryAction,
  reviewDateKnowledgeAction,
  upToDateKnowledgeAction,
  writeEntryAction,
  type DraftVersionCheck,
  type KnowledgeActionAnswer,
  type KnowledgeConflict,
  type LandedEntry,
} from "../actions/knowledge";
import { postUploadPart } from "./upload-part";
import css from "./knowledge.module.css";
import { personalContextSource } from "./personal-context-source";
import { filled } from "../../slots";
import { usePhone } from "./use-phone";
import { useRecordComments } from "./use-record-comments";
import { useRecordPin } from "./use-record-pin";

export interface KnowledgeClientProps {
  scene: {
    namespace: string;
    namespaceId: string;
    spaceId: string;
    spaceSlug: string;
    navigation: RouteNavigation;
  };
  webBase: string;
  spaceName: string;
  role: "owner" | "admin" | "contributor" | "viewer" | null;
  closed?: WritesClosed;
  /** Why writing in this space is blocked (archived or held). */
  readOnlyReason?: string;
  pin?: RecordPinState;
  personalContext?: {
    sessionKey: string;
    access: PersonalContextAccess;
  };
  viewer: { name: string; initials: string };
  /** Absent when the address has emptied. */
  resolved?: ResolvedKnowledge;
  address: string;
  reader: string;
  viewerPersonId: string;
  readAt: number;
  timeZone: string;
  review?: KnowledgeReviewData;
  wayToChange?: Awaited<ReturnType<typeof readWayToChange>>;
  healthSummary?: KnowledgeHealthSummary;
  startEditing?: boolean;
  /** The ID of a proposed change to open in the editor. */
  openEdit?: string;
  reviewMode: boolean;
  focusedRequestKey?: string;
  today: string;
  needsTool: boolean;
  /** Whether the server sends email (adds email recall warning on erase). */
  emailOffered?: boolean;
  /** A host's line, above the page's own notices. */
  hostBanner?: ReactNode;
}

type EraseTarget =
  | { kind: "entry"; entryId: string; name: string }
  | {
      kind: "version";
      entryId: string;
      version: number;
      name: string;
    }
  | {
      kind: "proposal";
      proposalUuid: string;
      name: string;
      requestKey?: string;
    };

type EraseReview = {
  target: EraseTarget;
  scopeKey: string;
  key: string;
  preview?: EraseKnowledgePreview | null;
  generation: number;
  changed?: boolean;
  nameMismatch?: boolean;
};

function sendErase(
  target: EraseTarget,
  scope: {
    namespace: string;
    space: string;
    reader: string;
    idempotencyKey: string;
  },
  fields:
    { confirm: false } | { confirm: true; name: string; confirmation?: string },
) {
  const input = { ...scope, ...fields };
  switch (target.kind) {
    case "entry":
      return eraseEntryAction({ ...input, entry: target.entryId });
    case "version":
      return eraseVersionAction({
        ...input,
        entry: target.entryId,
        version: target.version,
      });
    case "proposal":
      return eraseProposalAction({ ...input, proposal: target.proposalUuid });
  }
}

const emptyDraft: Draft = {
  folder: "",
  name: "",
  summary: "",
  body: "",
  rule: false,
};

type KeptEntryDraft = {
  name?: string;
  summary?: string;
  body?: string;
  folder?: string;
  folderPath?: string[];
  rule?: boolean;
  reviewBy?: string;
  removedFileKeys?: string[];
  replacedRemoved?: { id: string; path?: string };
  baseVersion: number;
};

function toKeptEntryDraft(
  draft: Draft,
  base: Draft,
  baseVersion: number,
  creating: boolean,
  replacedRemoved?: { id: string; path?: string },
): KeptEntryDraft {
  const folderDiffers =
    draft.folder !== base.folder ||
    !sameFolderPaths(draft.folderPath, base.folderPath);
  const keepFolder =
    folderDiffers || (creating && Boolean(draft.folder.trim()));
  const currentKeys = new Set((draft.attachments ?? []).map(attachmentKey));
  const removedFileKeys = (base.attachments ?? [])
    .map(attachmentKey)
    .filter((key) => !currentKeys.has(key));
  return {
    ...(draft.name.trim() !== base.name.trim() ? { name: draft.name } : {}),
    ...(draft.summary.trim() !== base.summary.trim()
      ? { summary: draft.summary }
      : {}),
    ...(draft.body !== base.body ? { body: draft.body } : {}),
    ...(keepFolder
      ? {
          folder: draft.folder,
          ...(draft.folderPath ? { folderPath: [...draft.folderPath] } : {}),
        }
      : {}),
    ...(Boolean(draft.rule) !== Boolean(base.rule)
      ? { rule: Boolean(draft.rule) }
      : {}),
    ...(draft.reviewBy !== base.reviewBy && draft.reviewBy !== undefined
      ? { reviewBy: draft.reviewBy }
      : {}),
    ...(removedFileKeys.length > 0 ? { removedFileKeys } : {}),
    ...(creating && replacedRemoved
      ? {
          replacedRemoved: {
            id: replacedRemoved.id,
            ...(replacedRemoved.path !== undefined
              ? { path: replacedRemoved.path }
              : {}),
          },
        }
      : {}),
    baseVersion,
  };
}

function applyKeptEntryDraft(base: Draft, stored: KeptEntryDraft): Draft {
  const removedSet = new Set(stored.removedFileKeys ?? []);
  const attachments =
    removedSet.size > 0 && base.attachments
      ? base.attachments.filter((file) => !removedSet.has(attachmentKey(file)))
      : base.attachments;
  return {
    ...base,
    ...(stored.name !== undefined ? { name: stored.name } : {}),
    ...(stored.summary !== undefined ? { summary: stored.summary } : {}),
    ...(stored.body !== undefined ? { body: stored.body } : {}),
    ...(stored.folder !== undefined
      ? { folder: stored.folder, folderPath: stored.folderPath }
      : {}),
    ...(stored.rule !== undefined ? { rule: stored.rule } : {}),
    ...(stored.reviewBy !== undefined ? { reviewBy: stored.reviewBy } : {}),
    attachments,
  };
}

function keptFromSession(session: EditorSession): KeptEntryDraft | undefined {
  if (session.proposal) return undefined;
  const draft = { ...session.draft, attachmentFile: undefined };
  if (!hasDraftChanges(draft, session.base)) return undefined;
  return toKeptEntryDraft(
    draft,
    session.base,
    session.version,
    session.creating,
    session.replacedRemoved,
  );
}

function sameKeptDraft(a: KeptEntryDraft, b: KeptEntryDraft): boolean {
  return (
    a.baseVersion === b.baseVersion &&
    a.name === b.name &&
    a.summary === b.summary &&
    a.body === b.body &&
    a.folder === b.folder &&
    sameFolderPaths(a.folderPath, b.folderPath) &&
    a.rule === b.rule &&
    a.reviewBy === b.reviewBy &&
    a.replacedRemoved?.id === b.replacedRemoved?.id &&
    a.replacedRemoved?.path === b.replacedRemoved?.path &&
    (a.removedFileKeys?.length ?? 0) === (b.removedFileKeys?.length ?? 0) &&
    (a.removedFileKeys ?? []).every(
      (key, index) => key === b.removedFileKeys?.[index],
    )
  );
}

let nextEditorSession = 0;

function nextSessionId() {
  nextEditorSession += 1;
  return nextEditorSession;
}

type EditorSession = {
  sessionId: number;
  creating: boolean;
  namesFolder?: boolean;
  recordId: string;
  recordKey?: string;
  version: number;
  base: Draft;
  draft: Draft;
  replacedRemoved?: { id: string; path?: string };
  pendingConflict?: KnowledgeConflict;
  beforeUsingLatest?: Pick<
    EditorSession,
    "base" | "draft" | "version" | "pendingConflict" | "proposal"
  >;
  pendingRemoved?: { who?: string; date?: string };
  proposal?: ProposalEdit;
  cancelHref?: string;
};

type ProposalEdit = {
  changeId: string;
  hash: string;
  inForce: Draft;
  /** The text read is already this person's held edit. */
  edited: boolean;
  stepUpHref?: string;
};

function proposalSession(change: ReviewChange): EditorSession | undefined {
  if (!change.editable || !change.hash) return;
  const { read, inForce } = change.editable;
  const creating = change.kind === "new";
  return {
    sessionId: 0,
    creating,
    recordId: creating ? change.id : change.entryId,
    version: change.writtenFor ?? 1,
    base: read,
    draft: read,
    proposal: {
      changeId: change.id,
      hash: change.hash,
      inForce,
      edited: Boolean(change.edited),
      stepUpHref: change.stepUp?.href,
    },
  };
}

type PendingLeave = Location | { href: string; proceed?: () => void };

function publishMarker(
  submitted: EditorSession,
  builtPath: string,
  isKeptCreate: boolean,
) {
  return JSON.stringify([
    submitted.creating
      ? isKeptCreate
        ? ["create-kept", submitted.replacedRemoved?.id ?? ""]
        : ["create", builtPath]
      : submitted.recordId,
    submitted.version,
    submitted.draft.folderPath ?? [submitted.draft.folder],
    submitted.draft.name,
    submitted.draft.summary,
    submitted.draft.body,
    submitted.draft.attachments?.map((file) => file.id),
    submitted.draft.attachmentFile && [
      submitted.draft.attachmentFile.name,
      submitted.draft.attachmentFile.size,
      submitted.draft.attachmentFile.lastModified,
    ],
  ]);
}

type NotMeTarget =
  { kind: "version"; version: number } | { kind: "mark"; mark: string };

type TakeBackSession = {
  namespace: string;
  space: string;
  entryId: string;
  entryPath: string;
  reader: string;
  target: NotMeTarget;
  confirmKey: string;
  effects: readonly string[];
  pending: boolean;
  outcome?: WriteOutcome;
};

type BannerReceipt = {
  tone: "success" | "warning" | "info";
  title: string;
  detail?: string;
  backHref?: string;
  backLabel?: string;
  /** Where the reader finds what they just sent. */
  seeHref?: string;
  /** Holds the page while its address is empty. */
  keeps?: boolean;
  removal?: true;
  /** Shown inside the desktop review drawer after erasing a proposal. */
  forProposal?: true;
  /** Entry ID to check after refreshing History for a version erasure. */
  versionErasedEntryId?: string;
  /** Goes when the editor closes or the next publish is answered. */
  refusal?: boolean;
};

// Module state outlives navigation and sign-out, and paths can be reused.
let pendingReceipt: { target: string; value: BannerReceipt } | undefined;

function keepPendingReceipt(receipt: typeof pendingReceipt) {
  pendingReceipt = receipt;
}

function receiptPathKey(target: string): string {
  try {
    return new URL(target, "https://lorebay.example.com").pathname
      .replace(/\/+$/u, "")
      .toLowerCase();
  } catch {
    return target.replace(/\/+$/u, "").toLowerCase();
  }
}

function takeMatchingPendingReceipt(target: string): BannerReceipt | undefined {
  return pendingReceipt?.target === target ? pendingReceipt.value : undefined;
}

function folderLabel(
  root: Folder,
  path: readonly string[],
  rootName: string,
): string {
  return folderPathLabel(root, path, rootName);
}

function resolveFolderSegments(
  t: Translate,
  draft: Pick<Draft, "folder" | "folderPath">,
): { ok: true; segments: string[] } | { ok: false; error: string } {
  if (draft.folderPath !== undefined) {
    return { ok: true, segments: [...draft.folderPath] };
  }
  const segments = customFolderPathSegments(draft.folder, knowledgeRootName(t));
  if (!segments) {
    return {
      ok: false,
      error: t("web.library.editor.invalidFolderName"),
    };
  }
  return { ok: true, segments };
}

// The server takes only what differs, laid over the text its hash names.
function proposalChanges(t: Translate, draft: Draft, base: Draft) {
  const changed = draftChanges(draft, base);
  let path: string | undefined;
  if (changed.folder) {
    const folder = resolveFolderSegments(t, draft);
    if (!folder.ok) return folder;
    path = [...folder.segments, base.path?.split("/").at(-1)].join("/");
  }
  const edit = {
    ...(path ? { path } : {}),
    ...(changed.name ? { name: draft.name.trim() || null } : {}),
    ...(changed.summary ? { summary: draft.summary.trim() } : {}),
    ...(changed.body ? { content: draft.body } : {}),
  };
  return {
    ok: true as const,
    edit: Object.keys(edit).length > 0 ? edit : undefined,
  };
}

/** A proposed new folder is no option until its entry is approved. */
function editorFolders(
  options: ReturnType<typeof knowledgeFolderOptions>,
  { base, proposal }: EditorSession,
) {
  const path = base.folderPath;
  if (!proposal || !path) return options;
  const found = options.findIndex((option) =>
    sameFolderPaths(option.path, path, true),
  );
  if (found < 0) return [...options, { path, label: base.folder }];
  // Paths differing only in case are one folder; the picker selects by the proposal's spelling.
  return options.map((option, index) =>
    index === found ? { ...option, path } : option,
  );
}

/** The proposal as approved with the decider's text, for the settled preview. */
function withEdit(
  proposal: ReviewProposal,
  changeId: string,
  draft: Draft,
  edit: NonNullable<Parameters<typeof approveProposalAction>[0]["edit"]>,
): ReviewProposal {
  const changes = proposal.changes.map((change) =>
    change.id === changeId
      ? {
          ...change,
          ...(edit.name ? { name: edit.name, title: edit.name } : {}),
          ...(edit.summary !== undefined ? { summary: edit.summary } : {}),
          ...(edit.content !== undefined
            ? {
                before: change.editable?.inForce.body ?? change.before,
                after: edit.content,
                body: edit.content,
                textUnchanged: undefined,
              }
            : {}),
          ...(edit.path && change.destinationPath
            ? { destinationPath: draft.folderPath }
            : {}),
        }
      : change,
  );
  return { ...proposal, changes };
}

const maxRecoveryPathAttempts = 10;

function pathConflicts(path: string, taken: ReadonlySet<string>): boolean {
  const key = path.toLowerCase();
  if (taken.has(key)) return true;
  const prefix = `${key}/`;
  for (const existing of taken) {
    if (existing.startsWith(prefix)) return true;
  }
  return false;
}

function hasAncestorConflict(
  path: string,
  taken: ReadonlySet<string>,
): boolean {
  const parts = path.toLowerCase().split("/").slice(0, -1);
  let prefix = "";
  for (const part of parts) {
    prefix = prefix ? `${prefix}/${part}` : part;
    if (taken.has(prefix)) return true;
  }
  return false;
}

function nextFreeEntryPath(
  candidate: string,
  taken: ReadonlySet<string>,
): string {
  if (!pathConflicts(candidate, taken)) return candidate;
  let suffix = 2;
  while (pathConflicts(`${candidate}-${String(suffix)}`, taken)) {
    suffix += 1;
  }
  return `${candidate}-${String(suffix)}`;
}

function buildEntryPath(
  t: Translate,
  draft: Pick<Draft, "folder" | "folderPath" | "name">,
): { ok: true; path: string } | { ok: false; error: string } {
  const folder = resolveFolderSegments(t, draft);
  if (!folder.ok) return folder;
  const leaf = slugifyKnowledgeSegment(draft.name);
  if (!leaf || leaf === "." || leaf === "..") {
    return { ok: false, error: t("web.library.client.invalidTitle") };
  }
  return {
    ok: true,
    path: folder.segments.length
      ? `${folder.segments.join("/")}/${leaf}`
      : leaf,
  };
}

type KnowledgeAddressProps = Omit<KnowledgeClientProps, "address"> & {
  linkedComment?: string;
  linkedChangeUuid?: string;
};

type WorkspaceProps = Omit<KnowledgeAddressProps, "resolved"> & {
  resolved: ResolvedKnowledge;
  gone: boolean;
  replaced: boolean;
  editor?: EditorSession;
  setEditor: Dispatch<SetStateAction<EditorSession | undefined>>;
  leaving: "away" | "back" | undefined;
  setLeaving: Dispatch<SetStateAction<"away" | "back" | undefined>>;
  focusStore: KnowledgeFocusStore | undefined;
};

function formatMarkSummary(
  t: Translate,
  marked: readonly { cleared: readonly string[] }[],
  refused: readonly { message: string }[],
  outcome: "done" | "partly_done",
): { kind: "done" | "partly_done"; message: string } {
  if (outcome === "partly_done" || refused.length > 0) {
    return {
      kind: "partly_done",
      message: t("web.library.reading.markedPartlySummary", {
        marked: marked.length,
        refused: refused.length,
        details: refused
          .map((item) => item.message)
          .filter(Boolean)
          .join(" "),
      }),
    };
  }
  const cleared = marked.reduce((sum, item) => sum + item.cleared.length, 0);
  return {
    kind: "done",
    message: t("web.library.reading.markedSummary", {
      marked: marked.length,
      cleared,
    }),
  };
}

export function KnowledgeClient({ address, ...props }: KnowledgeClientProps) {
  const { scene, reviewMode, focusedRequestKey } = props;
  const searchParams = useSearchParams();
  const linkedComment = searchParams.get("comment") ?? undefined;
  const linkedChangeUuid = focusedRequestKey
    ? searchParams.get("change")?.toLowerCase()
    : undefined;
  return (
    <KnowledgeAddress
      key={viewStateKey(
        scene.namespaceId,
        scene.spaceId,
        props.reader,
        address,
        reviewMode,
        focusedRequestKey,
        linkedChangeUuid,
      )}
      {...props}
      linkedComment={linkedComment}
      linkedChangeUuid={linkedChangeUuid}
    />
  );
}

function KnowledgeAddress({ resolved, ...props }: KnowledgeAddressProps) {
  const { knowledgeFocus } = useSpacePanelKept();
  const [held, setHeld] = useState(resolved);
  const [editor, setEditor] = useState<EditorSession>();
  // "away": the draft closed for another address. "back": it closed for this one, which may still be empty.
  const [leaving, setLeaving] = useState<"away" | "back">();
  const { replaced, kept, shown, gone, routeKey } = resolveKeptKnowledge(
    held,
    resolved,
    editor !== undefined || leaving === "away",
  );
  if (!kept && resolved && resolved !== held) setHeld(resolved);
  if (!shown || !routeKey) notFound();

  return (
    <KnowledgeWorkspace
      key={routeKey}
      {...props}
      resolved={shown}
      gone={gone}
      replaced={replaced}
      editor={editor}
      setEditor={setEditor}
      leaving={leaving}
      setLeaving={setLeaving}
      focusStore={knowledgeFocus}
    />
  );
}

function spaceHref(
  webBase: string,
  id: RouteId,
  params: Readonly<Record<string, string>>,
) {
  return basedRouteHref(webBase, id, params) ?? routePath(id, params);
}

function watchConnection(update: () => void) {
  window.addEventListener("online", update);
  window.addEventListener("offline", update);
  return () => {
    window.removeEventListener("online", update);
    window.removeEventListener("offline", update);
  };
}

const initiallyOnline = () => false;

function KnowledgeWorkspace({
  scene,
  webBase,
  spaceName,
  role,
  closed,
  readOnlyReason,
  pin,
  personalContext,
  viewer,
  resolved,
  gone,
  replaced,
  editor,
  setEditor,
  leaving,
  setLeaving,
  reader,
  viewerPersonId,
  readAt,
  timeZone,
  review,
  wayToChange,
  healthSummary,
  startEditing,
  openEdit,
  reviewMode,
  focusedRequestKey,
  linkedComment,
  linkedChangeUuid,
  today,
  needsTool,
  emailOffered = false,
  hostBanner,
  focusStore,
}: WorkspaceProps) {
  const locale = useLocale();
  const t = useTranslations();
  const decisionOutcomes = useDecisionOutcomes(scene.namespaceId);
  const format = useFormats();
  const rootName = knowledgeRootName(t);
  const router = useRouter();
  const navigate = useAppNavigate();
  const phone = usePhone("(width < 1000px)");
  const offlineRetry = useContext(FrameOfflineRetry);
  const browserOffline = useSyncExternalStore(
    watchConnection,
    isBrowserOffline,
    initiallyOnline,
  );
  const offline = offlineRetry !== null || browserOffline;
  const formId = useId();
  const knowledgeBase = useMemo(
    () =>
      spaceHref(webBase, "knowledge", {
        namespace: scene.namespace,
        space: scene.spaceSlug,
      }),
    [webBase, scene.namespace, scene.spaceSlug],
  );
  const currentEntry =
    resolved.mode === "entry" || resolved.mode === "history"
      ? resolved.entry
      : undefined;
  const entryTakeBackLocked = Boolean(
    currentEntry &&
    decisionOutcomes.locked(entryTakeBackDecisionId(currentEntry.id)),
  );
  const entryHref = useMemo(
    () =>
      currentEntry
        ? knowledgeHref(
            knowledgeBase,
            levelsAt(resolved.root, resolved.path),
            currentEntry,
          )
        : undefined,
    [knowledgeBase, resolved.root, resolved.path, currentEntry],
  );
  const folderHref = useMemo(
    () => knowledgeHref(knowledgeBase, levelsAt(resolved.root, resolved.path)),
    [knowledgeBase, resolved.root, resolved.path],
  );
  const currentUrlPath =
    resolved.mode === "history" && entryHref
      ? `${entryHref}/history`
      : (entryHref ?? folderHref);
  const receiptTarget = (href: string, entryId: string | undefined) =>
    viewStateKey(
      reader,
      scene.namespaceId,
      scene.spaceId,
      entryId ?? null,
      receiptPathKey(href),
    );
  const currentReceiptTarget = receiptTarget(currentUrlPath, currentEntry?.id);
  const allEntries = useMemo(() => entriesIn(resolved.root), [resolved.root]);
  const availableEntries = useMemo(
    () => allEntries.filter(({ removed }) => !removed),
    [allEntries],
  );
  const folderOptions = useMemo(
    () => knowledgeFolderOptions(resolved.root, format.compare),
    [resolved.root, format.compare],
  );
  const folderByEntryId = useMemo(
    () =>
      new Map(
        allEntries.map((item) => [
          item.id,
          folderLabel(resolved.root, item.canonicalPath ?? [], rootName),
        ]),
      ),
    [allEntries, resolved.root, rootName],
  );
  const entryUrlById = useMemo(
    () =>
      new Map(
        allEntries.map((item) => [
          item.id,
          knowledgeHref(
            knowledgeBase,
            levelsAt(resolved.root, item.canonicalPath ?? []),
            item,
          ),
        ]),
      ),
    [allEntries, knowledgeBase, resolved.root],
  );
  const entryLinks = useMemo(
    () =>
      knowledgeLinks(resolved.root, knowledgeBase, availableEntries, {
        base: webBase,
        navigation: scene.navigation,
      }).markdown,
    [resolved.root, knowledgeBase, availableEntries, webBase, scene.navigation],
  );

  const hasPersonalContext = Boolean(personalContext);
  const refreshApp = useAppRefresh();
  const contextSource = useMemo(
    () =>
      hasPersonalContext
        ? personalContextSource(
            { webBase, namespace: scene.namespaceId, space: scene.spaceId },
            refreshApp,
          )
        : undefined,
    [hasPersonalContext, refreshApp, scene.namespaceId, scene.spaceId, webBase],
  );
  const { query, onQuery, search } = useKnowledgeSearch({
    base: webBase,
    reader,
    namespaceId: scene.namespaceId,
    spaceId: scene.spaceId,
    folder: resolved.path,
    revision: resolved.root,
    released: isReleased("knowledge_search", scene.navigation.released),
  });
  const [order, setOrder] = useState<KnowledgeOrder>("name");
  const [dialog, setDialog] = useState<EntryDialog | undefined>(undefined);
  const publishingRef = useRef(false);
  const [publishOutcome, setPublishOutcome] = useState<GoalDecisionResult>();
  const [publishProposalKey, setPublishProposalKey] = useState<string>();
  const sendingPublish = publishOutcome?.kind === "pending";
  const [takeBackDialog, setTakeBackDialog] = useState<
    TakeBackSession | undefined
  >(undefined);
  const takeBackRef = useRef(false);
  const notMeMessages = useNotMeMessages();
  const [markPending, setMarkPending] = useState(false);
  const markRef = useRef(false);
  const [reviewDateDialog, setReviewDateDialog] = useState<
    | {
        entryId: string;
        value: string | null;
        pending: boolean;
        outcome?: WriteOutcome;
      }
    | undefined
  >(undefined);
  const [removeTarget, setRemoveTarget] = useState<RemoveTarget | undefined>(
    undefined,
  );
  const [removeWrite, setRemoveWrite] = useState<"sending" | "unknown">();
  const [eraseReview, setEraseReview] = useState<EraseReview>();
  const eraseTarget = eraseReview?.target;
  const [eraseAttempts, setEraseAttempts] = useState(
    () => new Map<string, { review: EraseReview; name: string }>(),
  );
  const [eraseWrite, setEraseWrite] = useState<"sending" | "unknown">();
  const erasingRef = useRef(false);
  const conflict = editor?.pendingConflict?.conflict;
  const savedConflict = editor?.beforeUsingLatest?.pendingConflict;
  const removedEntry = editor?.pendingRemoved;
  const [pendingLeave, setPendingLeave] = useState<PendingLeave | undefined>(
    undefined,
  );
  const [receipt, setReceipt] = useState<BannerReceipt | undefined>(() =>
    takeMatchingPendingReceipt(currentReceiptTarget),
  );
  const [kept, setKept] = useState(false);
  const [localDecisions, setLocalDecisions] = useState<
    Record<string, Decision>
  >({});
  const [settledProposals, setSettledProposals] = useState<
    Record<string, ReviewProposal>
  >({});
  const [settledRoots, setSettledRoots] = useState<
    Readonly<Record<string, Folder>>
  >({});
  const [focusOutcome, setFocusOutcome] = useState<WriteOutcome | undefined>();
  const [takenBack, setTakenBack] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [revisedProposals, setRevisedProposals] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const decidingRef = useRef(new Set<string>());
  const [settledBodies, setSettledBodies] = useState<
    ReadonlyMap<string, string>
  >(() => new Map());
  const [copiedMessage, setCopiedMessage] = useState<string | undefined>(
    undefined,
  );
  const [manualCopy, setManualCopy] = useState<string | undefined>(undefined);

  useEffect(() => {
    if (pendingReceipt?.target === currentReceiptTarget) {
      keepPendingReceipt(undefined);
    }
  }, [currentReceiptTarget, receipt]);

  // Back during a slow navigation must not leave the old entry behind.
  useEffect(() => {
    const stay = () => {
      startTransition(() => {
        setLeaving(undefined);
      });
    };
    window.addEventListener("popstate", stay);
    return () => {
      window.removeEventListener("popstate", stay);
    };
  }, [setLeaving]);

  const holdMove = useContext(HoldMove);
  const registerLeaveGuard = useContext(RegisterLeaveGuard);
  const watchLiveSpace = useContext(WatchLiveSpace);
  useEffect(
    () => watchLiveSpace(scene.spaceId),
    [scene.spaceId, watchLiveSpace],
  );
  const editing = editor !== undefined;
  useEffect(() => (editing ? holdMove() : undefined), [editing, holdMove]);
  const [attachmentOfflineFor, setAttachmentOfflineFor] = useState<string>();
  const attachmentOffline =
    attachmentOfflineFor !== undefined &&
    attachmentOfflineFor === currentEntry?.id;
  useEffect(() => {
    if (!attachmentOffline) return;
    const clear = () => {
      setAttachmentOfflineFor(undefined);
    };
    window.addEventListener("online", clear);
    return () => {
      window.removeEventListener("online", clear);
    };
  }, [attachmentOffline]);
  const keptOwner = useContext(KeptDraftOwner);
  const forgetKeptDraft = useForgetKeptDraft();
  const baseCheckInFlightRef = useRef(
    new Map<string, Promise<DraftVersionCheck>>(),
  );
  const openEditSeqRef = useRef(0);
  const activeEntryIdRef = useRef<string | undefined>(
    resolved.mode === "entry" ? resolved.entry.id : undefined,
  );
  useEffect(() => {
    activeEntryIdRef.current =
      resolved.mode === "entry" ? resolved.entry.id : undefined;
  }, [resolved]);
  const [readerDraftCheck, setReaderDraftCheck] = useState<{
    key: string;
    status: "checking" | "ready" | "erased" | "unknown";
  }>();
  const [draftCheckAttempt, setDraftCheckAttempt] = useState(0);
  const newDraftKey = `knowledge:${scene.spaceId}:new`;
  const entryDraftKey = currentEntry
    ? `knowledge:${scene.spaceId}:entry:${currentEntry.id}`
    : undefined;
  const [savedEntryDraft, setSavedEntryDraft, , entryDraftSaved] = useKeptDraft<
    KeptEntryDraft | undefined
  >(entryDraftKey, "draft", undefined);
  const [savedNewDraft, setSavedNewDraft, , newDraftSaved] = useKeptDraft<
    KeptEntryDraft | undefined
  >(newDraftKey, "draft", undefined);
  const isPersistedDraftKind = editor !== undefined && !editor.proposal;
  const editingCurrentEntry =
    isPersistedDraftKind &&
    !editor.creating &&
    editor.recordId === currentEntry?.id;
  const expectedKept = isPersistedDraftKind
    ? keptFromSession(editor)
    : undefined;
  const storedKept = isPersistedDraftKind
    ? editor.creating
      ? savedNewDraft
      : editingCurrentEntry
        ? savedEntryDraft
        : undefined
    : undefined;
  const activeDraftSaved = isPersistedDraftKind
    ? editor.creating
      ? newDraftSaved
      : editingCurrentEntry
        ? entryDraftSaved
        : false
    : false;
  const draftDirty =
    editor !== undefined && hasDraftChanges(editor.draft, editor.base);
  const draftSaved =
    isPersistedDraftKind &&
    draftDirty &&
    editor.draft.attachmentFile === undefined &&
    !removedEntry &&
    (editor.creating || !currentEntry?.removed) &&
    activeDraftSaved &&
    expectedKept !== undefined &&
    storedKept !== undefined &&
    sameKeptDraft(expectedKept, storedKept);
  const unsaved = draftDirty && !draftSaved;
  function writeDraftFor(
    session: EditorSession,
    next: KeptEntryDraft | undefined,
  ) {
    if (session.proposal) return;
    if (session.creating) {
      setSavedNewDraft(next);
      if (next === undefined) forgetKeptDraft(newDraftKey);
    } else if (session.recordId === currentEntry?.id && entryDraftKey) {
      setSavedEntryDraft(next);
      if (next === undefined) forgetKeptDraft(entryDraftKey);
    } else if (next === undefined) {
      forgetKeptDraft(`knowledge:${scene.spaceId}:entry:${session.recordId}`);
    }
  }
  function syncDraftFor(session: EditorSession) {
    writeDraftFor(session, keptFromSession(session));
  }
  function clearDraftFor(creating: boolean, recordId: string) {
    if (creating) {
      setSavedNewDraft(undefined);
      forgetKeptDraft(newDraftKey);
    } else {
      if (recordId === currentEntry?.id) setSavedEntryDraft(undefined);
      forgetKeptDraft(`knowledge:${scene.spaceId}:entry:${recordId}`);
    }
  }
  const skipUnloadRef = useRef(false);
  const leaveGuardReleaseRef = useRef<(() => void) | undefined>(undefined);
  function releaseLeaveGuard() {
    leaveGuardReleaseRef.current?.();
    leaveGuardReleaseRef.current = undefined;
  }
  useEffect(() => {
    if (!unsaved) return;
    skipUnloadRef.current = false;
    const ask = (event: BeforeUnloadEvent) => {
      if (skipUnloadRef.current) return;
      event.preventDefault();
    };
    window.addEventListener("beforeunload", ask);
    return () => {
      window.removeEventListener("beforeunload", ask);
    };
  }, [unsaved]);
  useEffect(() => {
    if (!unsaved) return;
    const release = registerLeaveGuard((href, proceed) => {
      if (publishingRef.current) return true;
      setPendingLeave({ href, proceed });
      setDialog("discard");
      return true;
    });
    leaveGuardReleaseRef.current = release;
    return () => {
      release();
      if (leaveGuardReleaseRef.current === release) {
        leaveGuardReleaseRef.current = undefined;
      }
    };
  }, [unsaved, registerLeaveGuard]);
  useBackStep(editor !== undefined, true, () => {
    if (publishingRef.current) return true;
    if (unsaved) {
      setDialog("discard");
      return true;
    }
    setEditor(undefined);
    return false;
  });

  const attemptRef = useRef<
    | {
        marker: string;
        keys: Map<string, string>;
        keptPath?: string;
        /** How far the new file's store got, so a repeat sends only the rest. */
        uploaded?: { store: string; received: number };
      }
    | undefined
  >(undefined);
  const [unansweredMarker, setUnansweredMarker] = useState<string>();
  const [attachmentUpload, setAttachmentUpload] = useState<InlineUploadState>();
  const restoreAttemptRef = useRef<
    { entryId: string; from: number; version: number; key: string } | undefined
  >(undefined);
  const [restoreAttempt, setRestoreAttempt] = useState<{
    entryId: string;
    from: number;
    version: number;
    key: string;
  }>();
  const currentPublishMarker = (() => {
    if (!editor) return undefined;
    if (editor.creating) {
      if (editor.replacedRemoved) return publishMarker(editor, "", true);
      const built = buildEntryPath(t, editor.draft);
      if (!built.ok) return undefined;
      return publishMarker(editor, built.path, false);
    }
    return publishMarker(editor, "", false);
  })();
  const latestEditorRef = useRef(editor);
  useEffect(() => {
    latestEditorRef.current = editor;
  }, [editor]);
  const canWrite =
    !closed &&
    scene.navigation.permissions?.has("write_content") === true &&
    role !== null &&
    role !== "viewer";
  const proposalNotMe = useProposalNotMe({
    namespace: scene.namespaceId,
    space: scene.spaceId,
    selection: focusedRequestKey,
    enabled: canWrite,
    phone,
    refresh: () => {
      router.refresh();
    },
  });
  const proposedChanges =
    review?.proposals.flatMap((proposal) => proposal.changes) ?? [];
  const proposedChange = proposedChanges.find(
    (change) => change.id === editor?.proposal?.changeId,
  );
  const editedBody =
    editor?.proposal && (editor.draft.rule || editor.proposal.inForce.rule)
      ? editor.draft.body
      : undefined;
  const editedRuleLimit = useMemo(
    () =>
      proposedChange && editedBody !== undefined
        ? proposalRuleImpact(
            t,
            format,
            { entries: availableEntries, ruleLimit: review?.ruleLimit },
            // A move or rename counts no text, but the lead may have edited this one's.
            { ...proposedChange, kind: "edit" },
            editedBody,
          )
        : undefined,
    [
      t,
      format,
      availableEntries,
      review?.ruleLimit,
      proposedChange,
      editedBody,
    ],
  );
  // The proposal as it reads now, when it moved on from the text being edited.
  const revised =
    editor?.proposal && proposedChange?.hash !== editor.proposal.hash
      ? proposedChange && proposalSession(proposedChange)
      : undefined;
  const revisedRead = revised && proposedChange?.editable?.read;
  const blocked = !editor
    ? undefined
    : !canWrite
      ? (readOnlyReason ?? t("web.library.client.writeLost"))
      : editor.proposal && !proposedChange?.editable
        ? t(
            proposedChange?.stale && !proposedChange.staleReason
              ? "web.library.confirm.editsOutdated"
              : "web.library.confirm.editsClosed",
          )
        : undefined;
  const contributor = role === "contributor";
  const olderVersion =
    resolved.mode === "entry" ? resolved.olderVersion : undefined;
  const notKeptVersion =
    resolved.mode === "entry" ? resolved.notKeptVersion : undefined;
  const canShowEntryPin =
    !gone &&
    resolved.mode === "entry" &&
    !resolved.entry.proposed &&
    !resolved.entry.removed &&
    !olderVersion?.removal;
  const recordPin = useRecordPin({
    namespaceId: scene.namespaceId,
    spaceId: scene.spaceId,
    space: {
      name: spaceName,
      role,
      closed,
    },
    record: canShowEntryPin
      ? { id: resolved.entry.id, objectName: resolved.entry.name }
      : undefined,
    pin,
  });
  const canEditHere = canWrite && !olderVersion && !gone;
  const canRemoveHere =
    canEditHere &&
    !contributor &&
    resolved.mode === "entry" &&
    !resolved.entry.removed &&
    !resolved.entry.proposed;
  const sendingRemove = removeWrite === "sending";
  const sendingErase = eraseWrite === "sending";
  const hasEraseAuthority = role === "owner";
  const remainingContent =
    resolved.mode === "history"
      ? resolved.versions.filter(
          (item) => item.kind !== "erased" && item.kind !== "removed",
        )
      : [];
  const liveOnlyVersion =
    eraseTarget?.kind === "version" &&
    resolved.mode === "history" &&
    remainingContent.length === 1 &&
    remainingContent[0]?.n === eraseTarget.version;
  const removeStillMatches = removeTargetMatches(
    removeTarget,
    resolved,
    gone,
    canRemoveHere,
  );
  const removeInterrupted =
    dialog === "remove" && !removeStillMatches && !sendingRemove;
  const removalNotice =
    removeInterrupted && removeTarget
      ? removeInterruption(
          t,
          removeTarget,
          resolved,
          gone,
          canRemoveHere,
          removeWrite === "unknown",
        )
      : undefined;
  if (removeInterrupted) {
    setDialog(undefined);
    setRemoveTarget(undefined);
    setRemoveWrite(undefined);
    if (removalNotice)
      setReceipt({
        tone: "warning",
        title: removalNotice,
        removal: true,
        keeps: gone,
      });
  }
  if (dialog === "publish" && (blocked || revisedRead) && !sendingPublish) {
    setDialog(undefined);
  }
  if (dialog === "restore" && !canWrite) {
    setDialog(undefined);
  }
  if (
    reviewDateDialog &&
    !reviewDateDialog.pending &&
    (!canEditHere || notKeptVersion || (role !== "owner" && role !== "admin"))
  ) {
    setReviewDateDialog(undefined);
  }
  if (
    takeBackDialog &&
    takeBackDialog.target.kind === "mark" &&
    !takeBackDialog.pending &&
    (!canEditHere || notKeptVersion)
  ) {
    setTakeBackDialog(undefined);
  }
  const impact = ruleImpact(t, format, 0, 0, "", "");
  const isEmpty =
    resolved.mode === "landing" &&
    resolved.root.entries.length === 0 &&
    resolved.root.folders.length === 0;

  const agents = needsTool
    ? allowedRouteHref(
        webBase,
        scene.navigation,
        basedRouteHref(webBase, "my_agents"),
        "my_agents",
      )
    : undefined;

  function draftGoneFromEntry(
    entry: Extract<typeof resolved, { mode: "entry" }>,
    stored: KeptEntryDraft,
  ) {
    return entry.notKeptVersion?.requested === stored.baseVersion;
  }

  const checkDraftBase = useCallback(
    (entryId: string, version: number): Promise<DraftVersionCheck> => {
      const key = `${entryId}:${String(version)}`;
      const existing = baseCheckInFlightRef.current.get(key);
      if (existing) return existing;
      const promise = checkDraftVersionAction({
        namespace: scene.namespaceId,
        space: scene.spaceId,
        entry: entryId,
        version,
      })
        .then((result): DraftVersionCheck => {
          if (result.status === "ok" && result.base.id !== entryId) {
            return { status: "unknown" };
          }
          return result;
        })
        .catch((): DraftVersionCheck => ({ status: "unknown" }))
        .finally(() => {
          baseCheckInFlightRef.current.delete(key);
        });
      baseCheckInFlightRef.current.set(key, promise);
      return promise;
    },
    [scene.namespaceId, scene.spaceId],
  );

  function toDraftFromServerBase(
    base: Extract<DraftVersionCheck, { status: "ok" }>["base"],
  ): Draft {
    return {
      path: base.path,
      folder: folderLabel(resolved.root, base.folderPath, rootName),
      folderPath: [...base.folderPath],
      name: base.name,
      summary: base.summary,
      body: base.body,
      rule: base.rule,
      attachments: base.attachments,
    };
  }

  const savedDraftEntryId =
    resolved.mode === "entry" ? resolved.entry.id : undefined;
  const savedDraftLiveVersion =
    resolved.mode === "entry" ? (resolved.version ?? 1) : undefined;
  const savedDraftBaseVersion =
    resolved.mode === "entry" &&
    savedEntryDraft &&
    !draftGoneFromEntry(resolved, savedEntryDraft)
      ? savedEntryDraft.baseVersion
      : undefined;
  const savedDraftOpeningKey =
    savedDraftEntryId !== undefined &&
    savedDraftLiveVersion !== undefined &&
    savedDraftBaseVersion !== undefined &&
    savedDraftBaseVersion !== savedDraftLiveVersion
      ? `${savedDraftEntryId}:${String(savedDraftLiveVersion)}:${String(savedDraftBaseVersion)}`
      : undefined;
  const readerDraftCheckStatus =
    savedDraftOpeningKey !== undefined
      ? readerDraftCheck?.key === savedDraftOpeningKey
        ? readerDraftCheck.status
        : "checking"
      : undefined;
  const draftCheckFailed =
    !editor &&
    savedDraftOpeningKey !== undefined &&
    savedEntryDraft !== undefined &&
    readerDraftCheckStatus === "unknown";

  useEffect(() => {
    if (
      !savedDraftOpeningKey ||
      !savedDraftEntryId ||
      savedDraftBaseVersion === undefined
    )
      return;
    let cancelled = false;
    void checkDraftBase(savedDraftEntryId, savedDraftBaseVersion).then(
      (result) => {
        if (cancelled) return;
        if (result.status === "erased") {
          setSavedEntryDraft(undefined);
          forgetKeptDraft(
            `knowledge:${scene.spaceId}:entry:${savedDraftEntryId}`,
          );
          setReaderDraftCheck({ key: savedDraftOpeningKey, status: "erased" });
          return;
        }
        setReaderDraftCheck({
          key: savedDraftOpeningKey,
          status: result.status === "ok" ? "ready" : "unknown",
        });
      },
    );
    return () => {
      cancelled = true;
    };
  }, [
    checkDraftBase,
    draftCheckAttempt,
    forgetKeptDraft,
    savedDraftOpeningKey,
    savedDraftEntryId,
    savedDraftBaseVersion,
    scene.spaceId,
    setSavedEntryDraft,
  ]);

  function openCreateEditor(namesFolder = false) {
    if (!canWrite) return;
    const base: Draft = {
      folder:
        resolved.path.length > 0
          ? folderLabel(resolved.root, resolved.path, rootName)
          : "",
      folderPath: resolved.path.length > 0 ? [...resolved.path] : undefined,
      name: "",
      summary: "",
      body: "",
      rule: false,
    };
    const stored = readKeptDraft(keptOwner, newDraftKey, "draft") as
      KeptEntryDraft | undefined;
    setDialog(undefined);
    setAttachmentUpload(undefined);
    setEditor({
      sessionId: nextSessionId(),
      creating: true,
      namesFolder,
      recordId: "new",
      version: 1,
      base,
      draft: stored ? applyKeptEntryDraft(base, stored) : base,
      replacedRemoved: stored?.replacedRemoved,
    });
  }

  function finishOpenEditEditor(
    entry: Extract<typeof resolved, { mode: "entry" }>,
    stored: KeptEntryDraft | undefined,
    serverBase:
      Extract<DraftVersionCheck, { status: "ok" }>["base"] | undefined,
  ) {
    const livePath = [...entry.path, entry.entry.slug ?? entry.entry.id].join(
      "/",
    );
    const liveBase: Draft = {
      path: livePath,
      folder: folderLabel(entry.root, entry.path, rootName),
      folderPath: [...entry.path],
      name: entry.entry.name,
      summary: entry.entry.summary,
      body: entry.entry.body,
      rule: Boolean(entry.entry.rule),
      attachments: entry.entry.attachments,
    };
    const base =
      stored && serverBase ? toDraftFromServerBase(serverBase) : liveBase;
    setDialog(undefined);
    setAttachmentUpload(undefined);
    // Keep stored.baseVersion and its original server base so submission sends only user edits.
    setEditor({
      sessionId: nextSessionId(),
      creating: false,
      recordId: entry.entry.id,
      recordKey: entry.key,
      version: stored?.baseVersion ?? entry.version ?? 1,
      base,
      draft: stored ? applyKeptEntryDraft(base, stored) : liveBase,
    });
  }

  function openEditEditor() {
    if (
      !canEditHere ||
      resolved.mode !== "entry" ||
      resolved.entry.removed ||
      resolved.entry.proposed
    )
      return;
    const entryKey = `knowledge:${scene.spaceId}:entry:${resolved.entry.id}`;
    const stored = readKeptDraft(keptOwner, entryKey, "draft") as
      KeptEntryDraft | undefined;
    if (stored && draftGoneFromEntry(resolved, stored)) {
      clearDraftFor(false, resolved.entry.id);
      finishOpenEditEditor(resolved, undefined, undefined);
      return;
    }
    const liveVersion = resolved.version ?? 1;
    if (stored && stored.baseVersion !== liveVersion) {
      const snapshot = resolved;
      const openingKey = `${snapshot.entry.id}:${String(liveVersion)}:${String(stored.baseVersion)}`;
      const seq = ++openEditSeqRef.current;
      void checkDraftBase(snapshot.entry.id, stored.baseVersion).then(
        (result) => {
          if (
            openEditSeqRef.current !== seq ||
            activeEntryIdRef.current !== snapshot.entry.id ||
            latestEditorRef.current !== undefined
          ) {
            return;
          }
          if (result.status === "erased") {
            clearDraftFor(false, snapshot.entry.id);
            setReaderDraftCheck({ key: openingKey, status: "erased" });
            finishOpenEditEditor(snapshot, undefined, undefined);
            return;
          }
          if (result.status === "ok") {
            setReaderDraftCheck({ key: openingKey, status: "ready" });
            finishOpenEditEditor(snapshot, stored, result.base);
            return;
          }
          setReaderDraftCheck({ key: openingKey, status: "unknown" });
        },
      );
      return;
    }
    finishOpenEditEditor(resolved, stored, undefined);
  }

  const signInHref = (href?: string) =>
    allowedRouteHref(webBase, scene.navigation, href, [
      "request_link",
      "goal_link",
      "step_up_link",
    ]);

  function openProposalEditor(changeId: string, byAddress?: boolean) {
    const change = proposedChanges.find((item) => item.id === changeId);
    const session = change && canWrite && proposalSession(change);
    if (!session) return false;
    setDialog(undefined);
    setPublishOutcome(undefined);
    setReceipt(undefined);
    setAttachmentUpload(undefined);
    const stepUp = byAddress ? session.proposal?.stepUpHref : undefined;
    setEditor({
      ...session,
      sessionId: nextSessionId(),
      cancelHref: signInHref(stepUp),
    });
    return true;
  }

  const openedByAddressRef = useRef<string>(undefined);
  const openByAddress = useEffectEvent((changeId: string) => {
    if (!openProposalEditor(changeId, true)) {
      setReceipt({
        tone: "warning",
        title: t("web.library.confirm.editsUnavailable"),
      });
    }
    const url = new URL(window.location.href);
    url.searchParams.delete("edit");
    window.history.replaceState(window.history.state, "", url);
  });
  useEffect(() => {
    if (!openEdit || !review || openedByAddressRef.current === openEdit) return;
    openedByAddressRef.current = openEdit;
    openByAddress(openEdit);
  }, [openEdit, review]);

  const autoEditedRef = useRef(false);
  const openEditRef = useRef(openEditEditor);
  useEffect(() => {
    openEditRef.current = openEditEditor;
  });
  useEffect(() => {
    if (
      !startEditing ||
      autoEditedRef.current ||
      !canEditHere ||
      resolved.mode !== "entry" ||
      editor ||
      resolved.entry.removed ||
      resolved.entry.proposed
    )
      return;
    if (
      savedDraftOpeningKey &&
      readerDraftCheckStatus !== "ready" &&
      readerDraftCheckStatus !== "erased"
    )
      return;
    autoEditedRef.current = true;
    openEditRef.current();
    const url = new URL(window.location.href);
    if (url.searchParams.has("edit")) {
      url.searchParams.delete("edit");
      window.history.replaceState(
        null,
        "",
        url.pathname + url.search + url.hash,
      );
    }
  }, [
    canEditHere,
    editor,
    readerDraftCheckStatus,
    resolved,
    savedDraftOpeningKey,
    startEditing,
  ]);

  function idempotencyKeyFor(marker: string, part = "key"): string {
    if (attemptRef.current?.marker !== marker) {
      attemptRef.current = { marker, keys: new Map() };
    }
    const { keys } = attemptRef.current;
    const existing = keys.get(part);
    if (existing) return existing;
    const key = newIdempotencyKey();
    keys.set(part, key);
    return key;
  }

  // Going back cancels a navigation, so the editor's history step leaves first, even once closed.
  function leaveEditorFor(go: () => void) {
    void leaveBackStep().then(() => {
      setEditor(undefined);
      go();
    });
  }

  function leaveWithConfirm(href: string) {
    if (publishingRef.current) return;
    if (unsaved) {
      setPendingLeave({ href });
      setDialog("discard");
      return;
    }
    leaveEditorFor(() => {
      setLeaving("away");
      navigate(href);
    });
  }

  function openReview() {
    const request =
      resolved.mode === "folder" ? review?.waiting?.request : undefined;
    const params = new URLSearchParams({ view: "review" });
    if (request) params.set("request", request);
    leaveWithConfirm(`${knowledgeBase}?${params}`);
  }

  const waitingChanges =
    wayToChange?.entryId === currentEntry?.id ? wayToChange : undefined;
  const waitingTarget = waitingChanges?.link ?? waitingChanges?.ownLink;
  const changeHref = waitingTarget
    ? waitingTarget.request && entryHref
      ? `${entryHref}?request=${encodeURIComponent(waitingTarget.request)}`
      : `${knowledgeBase}?view=review`
    : undefined;
  const changeLink = changeHref
    ? {
        label: waitingChanges?.link
          ? t("web.library.client.review")
          : t("web.library.client.seeYourChange"),
        href: changeHref,
        variant: waitingChanges?.link
          ? ("primary" as const)
          : ("quiet" as const),
        open: () => {
          leaveWithConfirm(changeHref);
        },
      }
    : undefined;

  function navigateToLocation(next: Location) {
    keepPendingReceipt(undefined);
    const sameTarget =
      next.path.join("/") === resolved.path.join("/") &&
      next.entryId === currentEntry?.id;
    // A renamed entry keeps its folder and ID but has a new address to load.
    if (sameTarget && !next.entryHref) {
      if (editor) {
        setEditor(undefined);
        if (next.order !== undefined) setOrder(next.order);
        return;
      }
      if (resolved.mode !== "history" && !olderVersion) {
        setOrder(next.order ?? "name");
        return;
      }
    }
    const target = next.entryId
      ? allEntries.find((item) => item.id === next.entryId)
      : undefined;
    leaveEditorFor(() => {
      setLeaving("away");
      navigate(
        next.entryHref ??
          (target
            ? knowledgeHref(
                knowledgeBase,
                levelsAt(resolved.root, target.canonicalPath ?? next.path),
                target,
              )
            : knowledgeHref(knowledgeBase, levelsAt(resolved.root, next.path))),
      );
    });
  }

  function handleLocation(next: Location) {
    if (publishingRef.current) return;
    if (unsaved) {
      setPendingLeave(next);
      setDialog("discard");
      return;
    }
    navigateToLocation(next);
  }

  function handleQuery(next: string) {
    if (editor && next.trim()) {
      if (publishingRef.current) return;
      const run = () => {
        onQuery(next);
      };
      if (unsaved) {
        setPendingLeave({ href: currentUrlPath, proceed: run });
        setDialog("discard");
        return;
      }
      leaveEditorFor(run);
      return;
    }
    onQuery(next);
  }

  function handleAction(action: string) {
    if (publishingRef.current) return;
    if (action === "/new-entry" || action === "/new-folder") {
      const namesFolder = action === "/new-folder";
      if (editor) {
        if (unsaved) {
          setPendingLeave({
            href: currentUrlPath,
            proceed: () => {
              openCreateEditor(namesFolder);
            },
          });
          setDialog("discard");
          return;
        }
        leaveEditorFor(() => {
          openCreateEditor(namesFolder);
        });
        return;
      }
      openCreateEditor(namesFolder);
      return;
    }
    if (action === "/edit") {
      openEditEditor();
      return;
    }
    if (action === "/remove" && canRemoveHere) {
      setRemoveTarget({
        entryId: resolved.entry.id,
        name: resolved.entry.name,
        version: resolved.version ?? 1,
      });
      setRemoveWrite(undefined);
      setDialog("remove");
      return;
    }
    if (
      action === "/erase" &&
      hasEraseAuthority &&
      currentEntry &&
      !currentEntry.proposed &&
      !gone
    ) {
      openErase("erase", {
        kind: "entry",
        entryId: currentEntry.id,
        name: currentEntry.name,
      });
      return;
    }
    if (action === "/review") {
      openReview();
      return;
    }
    if (action === "/mark-up-to-date" && currentEntry) {
      void handleMarkUpToDate(currentEntry);
      return;
    }
    if (action === "/review-date" && currentEntry) {
      openReviewDateDialog(currentEntry);
      return;
    }
    if (action === "/history" && entryHref) {
      navigate(`${entryHref}/history`);
      return;
    }
    if (action === "/spaces") {
      navigate(spaceHref(webBase, "namespace", { namespace: scene.namespace }));
      return;
    }
    if (action === "/copy-link" && entryHref) {
      const shortLink = allowedRouteHref(
        webBase,
        scene.navigation,
        currentEntry?.shortLink,
        "knowledge_link",
        { spaceId: scene.spaceId },
      );
      const href = new URL(shortLink ?? entryHref, window.location.origin).href;
      void copyText(href).then(
        () => {
          setManualCopy(undefined);
          setCopiedMessage(t("web.library.client.linkCopied"));
        },
        () => {
          setManualCopy(href);
          setCopiedMessage(undefined);
        },
      );
      return;
    }
    const file = allowedRouteHref(
      webBase,
      scene.navigation,
      action,
      ["file", "file_link"],
      { spaceId: scene.spaceId },
    );
    if (!file) return;
    if (offline || isBrowserOffline()) {
      setAttachmentOfflineFor(currentEntry?.id);
      return;
    }
    window.open(file, "_blank", "noopener");
  }

  function closeEditor(dirty: boolean) {
    if (!editor || publishingRef.current || sendingPublish) return;
    if (editor.cancelHref) {
      leaveWithConfirm(editor.cancelHref);
      return;
    }
    if (dirty && !draftSaved) {
      setDialog("discard");
      return;
    }
    void leaveBackStep().then(() => {
      releaseLeaveGuard();
      setAttachmentUpload(undefined);
      setEditor(undefined);
    });
  }
  const historySelection =
    resolved.mode === "history"
      ? resolved.versions.find((item) => item.n === resolved.selected)
      : undefined;
  const confirmationBaseDraft: Draft | undefined =
    editor?.base ??
    (currentEntry
      ? {
          folder: folderLabel(resolved.root, resolved.path, rootName),
          name: currentEntry.name,
          summary: currentEntry.summary,
          body: currentEntry.body,
          rule: Boolean(currentEntry.rule),
        }
      : undefined);
  const confirmationDraft: Draft | undefined =
    editor?.draft ?? historySelection?.draft ?? confirmationBaseDraft;

  function focusNotMeTrigger() {
    requestAnimationFrame(() => {
      document
        .querySelector<HTMLButtonElement>(
          `button[data-confirm="not-me"]:not(:disabled)`,
        )
        ?.focus({ preventScroll: true });
    });
  }

  function latestParts(latest: KnowledgeConflict["conflict"]): EntryParts {
    const folderPath = latest.path.split("/").slice(0, -1);
    return {
      path: latest.path,
      name: latest.name,
      summary: latest.summary,
      body: latest.body,
      rule: latest.rule,
      folder: folderLabel(resolved.root, folderPath, rootName),
      folderPath,
      attachments: latest.attachments,
    };
  }

  function receiveConflict(
    current: EditorSession,
    pendingConflict: KnowledgeConflict | undefined,
    sent: Draft,
  ): EditorSession {
    const merged = pendingConflict?.merged;
    if (
      !pendingConflict ||
      merged === undefined ||
      hasDraftChanges(current.draft, sent)
    )
      return { ...current, pendingConflict, beforeUsingLatest: undefined };
    const { base, draft, version } = current;
    const rebased = rebaseDraft(
      draft,
      base,
      latestParts(pendingConflict.conflict),
      true,
    );
    return {
      ...current,
      base: rebased.base,
      draft: { ...rebased.draft, body: merged },
      version: pendingConflict.version,
      pendingConflict: undefined,
      beforeUsingLatest: { base, draft, version, pendingConflict },
    };
  }

  function showReceipt(
    targetHref: string,
    next: BannerReceipt | undefined,
    entryId: string | undefined,
  ) {
    if (!next) {
      keepPendingReceipt(undefined);
      return;
    }
    const target = receiptTarget(targetHref, entryId);
    if (target === currentReceiptTarget) {
      keepPendingReceipt(undefined);
      setReceipt(next);
    } else {
      keepPendingReceipt({ target, value: next });
    }
  }

  function applyProposedReceipt(
    {
      removed,
      requestKey,
    }: { removed: readonly string[]; requestKey: string | null },
    {
      backHref,
      creating = false,
      destination,
    }: {
      backHref?: string;
      creating?: boolean;
      destination?: { href: string; entryId?: string };
    },
  ) {
    const href = destination?.href ?? currentUrlPath;
    const targetEntryId = destination ? destination.entryId : currentEntry?.id;
    showReceipt(
      href,
      {
        tone: removed.length > 0 ? "warning" : "success",
        title: t(
          creating
            ? "web.library.client.sentForApprovalNew"
            : "web.library.client.sentForApproval",
        ),
        detail: removed.join(" ") || undefined,
        backHref,
        backLabel: creating
          ? t("web.library.client.backToFolder")
          : t("web.library.client.backToEntry"),
        seeHref: requestKey
          ? `${knowledgeBase}?view=review&request=${encodeURIComponent(requestKey)}`
          : undefined,
        keeps: true,
      },
      targetEntryId,
    );
    if (receiptPathKey(href) === receiptPathKey(currentUrlPath)) {
      router.refresh();
    } else {
      setLeaving("away");
      navigate(href);
    }
  }

  function finishWriteFailure(
    result: {
      ok: false;
      code: string;
      detail?: string;
      messageKey?: Parameters<Translate>[0];
    },
    fallback: string,
    refreshOnRefusal = false,
  ): GoalDecisionResult {
    const message = refusalText(t, result);
    if (result.code !== "unavailable") {
      attemptRef.current = undefined;
      if (refreshOnRefusal) router.refresh();
      return { kind: "refused", message: message ?? fallback };
    }
    return { kind: "unknown", message };
  }

  function isFileRefusal(answer: { status?: number; code?: string }) {
    return (
      answer.status === 413 ||
      Boolean(answer.code?.startsWith("file.")) ||
      answer.code === "validation.payload_too_large"
    );
  }

  /** The answer for a file that failed after its entry was moved. */
  function fileLeftBehind(
    landed: LandedEntry,
    meta?: {
      detail?: string;
      status?: number;
      code?: string;
      retryable?: boolean;
    },
  ): {
    ok: true;
    value: Extract<KnowledgeActionAnswer, { kind: "moved-partial" }>;
  } {
    return {
      ok: true,
      value: {
        kind: "moved-partial",
        ...landed,
        error: meta?.detail,
        ...(meta?.status !== undefined && { status: meta.status }),
        ...(meta?.code !== undefined && { code: meta.code }),
        ...(meta?.retryable !== undefined && { retryable: meta.retryable }),
        errorKey: meta?.detail
          ? undefined
          : "web.knowledge.refusal.movedPartialChanges",
      },
    };
  }

  /** Sends a new file to its store and reports it, which lands the write. */
  async function settleUpload(
    result: Awaited<ReturnType<typeof editEntryAction>>,
    submitted: EditorSession,
    marker: string,
  ) {
    if (!result.ok) return result;
    const answer: KnowledgeActionAnswer = result.value;
    if (answer.kind !== "upload") return { ok: true as const, value: answer };
    const { store, landed } = answer;
    const file = submitted.draft.attachmentFile;
    const attempt = attemptRef.current;
    if (!file || !attempt) return { ok: false as const, code: "rejected" };
    let received =
      attempt.uploaded?.store === store.storeId ? attempt.uploaded.received : 0;
    setDialog(undefined);
    setPublishOutcome(undefined);
    setPublishProposalKey(undefined);
    setAttachmentUpload({ phase: "sending", received });
    while (received < file.size) {
      const sent = await postUploadPart(webBase, reader, store, file, received);
      if (!sent.ok) {
        if (!sent.retryable) attemptRef.current = undefined;
        const messageKey = sent.status === 401 ? draftSignedOutKey : undefined;
        setAttachmentUpload({
          phase: sent.retryable ? "failed" : "refused",
          received,
          status: sent.status,
          code: sent.code,
          detail: sent.detail,
          messageKey,
        });
        if (landed) {
          return fileLeftBehind(landed, {
            detail: sent.detail,
            status: sent.status,
            code: sent.code,
            retryable: sent.retryable,
          });
        }
        return {
          ok: false as const,
          code: "upload_failed",
          status: sent.status,
          detail: sent.detail,
          messageKey,
        };
      }
      received = sent.received;
      attempt.uploaded = { store: store.storeId, received };
      setAttachmentUpload({ phase: "sending", received });
    }
    let reported: Awaited<ReturnType<typeof reportEntryFileAction>>;
    try {
      reported = await reportEntryFileAction({
        reader,
        namespace: scene.namespaceId,
        space: scene.spaceId,
        ...(submitted.creating
          ? {}
          : {
              entry: submitted.recordId,
              version: landed?.version ?? submitted.version,
            }),
        file: store.fileId,
        store: store.storeId,
        sent: received,
        idempotencyKey: idempotencyKeyFor(marker, `report:${store.storeId}`),
      });
    } catch (error) {
      setAttachmentUpload({
        phase: "failed",
        received,
        code:
          isBrowserOffline() || isDroppedConnection(error)
            ? "network"
            : "report.unknown",
      });
      return {
        ok: false as const,
        code: "upload_failed",
      };
    }
    // An unanswered report is repeated with the same keys, so it stays unknown.
    if (landed && !reported.ok && reported.code !== "unavailable") {
      setAttachmentUpload({
        phase: "refused",
        received,
        status: reported.status,
        code: reported.code,
        detail: reported.detail,
      });
      return fileLeftBehind(landed, {
        detail: reported.detail,
        status: reported.status,
        code: reported.code,
        retryable: false,
      });
    }
    if (!reported.ok) {
      if (reported.code === "unavailable") {
        setAttachmentUpload({
          phase: "failed",
          received,
          status: reported.status,
          code: "report.unknown",
        });
      } else {
        setAttachmentUpload({
          phase: "refused",
          received,
          status: reported.status,
          code: reported.code,
          detail: reported.detail,
        });
      }
      return {
        ok: false as const,
        code: "upload_failed",
        status: reported.status,
        detail: reported.detail,
      };
    }
    setAttachmentUpload({ phase: "sent", received });
    return reported;
  }

  const entryRouteHref = (path?: string) =>
    spaceHref(webBase, "knowledge", {
      namespace: scene.namespace,
      space: scene.spaceSlug,
      ...(path ? { path } : {}),
    });

  function navigateToEntryTarget(
    {
      id,
      path,
      removed,
    }: { id: string; path: string; removed: readonly string[] },
    label?: string,
  ) {
    const targetHref = entryRouteHref(path);
    const title = removed.length > 0 ? removed.join(" ") : label;
    showReceipt(
      targetHref,
      title
        ? { tone: removed.length > 0 ? "warning" : "success", title }
        : undefined,
      id,
    );
    if (receiptPathKey(targetHref) === receiptPathKey(currentUrlPath)) {
      setLeaving("back");
      router.refresh();
    } else {
      setLeaving("away");
      navigate(targetHref);
    }
  }

  async function handleMarkUpToDate(entry: {
    id: string;
    version?: number;
    canMark?: boolean;
    proposed?: boolean;
    removed?: unknown;
  }) {
    const version =
      entry.version ??
      (resolved.mode === "entry" ? resolved.version : undefined);
    if (
      !canEditHere ||
      notKeptVersion ||
      entry.proposed ||
      entry.removed ||
      entry.canMark !== true ||
      !version ||
      markRef.current
    ) {
      return;
    }
    markRef.current = true;
    setMarkPending(true);
    try {
      const idempotencyKey = idempotencyKeyFor(
        `up-to-date|${entry.id}|${String(version)}`,
      );
      const result = await upToDateKnowledgeAction({
        namespace: scene.namespaceId,
        space: scene.spaceId,
        reader,
        entries: [{ entry: entry.id, version }],
        idempotencyKey,
      });
      if (!result.ok) {
        const message =
          refusalText(t, result) ?? t("web.library.reading.markFailed");
        if (result.code !== "unavailable") {
          attemptRef.current = undefined;
          router.refresh();
        }
        setReceipt({ tone: "warning", title: message });
        return;
      }
      attemptRef.current = undefined;
      const summary = formatMarkSummary(
        t,
        result.value.marked,
        result.value.refused,
        result.value.outcome,
      );
      setReceipt({
        tone: summary.kind === "partly_done" ? "warning" : "success",
        title: summary.message,
      });
      router.refresh();
    } catch {
      setReceipt({
        tone: "warning",
        title: t("web.library.reading.markFailed"),
      });
    } finally {
      markRef.current = false;
      setMarkPending(false);
    }
  }

  function openReviewDateDialog(entry: {
    id: string;
    reviewBy?: string;
    proposed?: boolean;
    removed?: unknown;
  }) {
    if (
      !canEditHere ||
      notKeptVersion ||
      (role !== "owner" && role !== "admin") ||
      entry.proposed ||
      entry.removed
    ) {
      return;
    }
    setReviewDateDialog({
      entryId: entry.id,
      value: entry.reviewBy ?? null,
      pending: false,
    });
  }

  async function saveReviewDate() {
    if (
      !reviewDateDialog ||
      reviewDateDialog.pending ||
      !canEditHere ||
      notKeptVersion ||
      (role !== "owner" && role !== "admin")
    ) {
      return;
    }
    const current = reviewDateDialog;
    setReviewDateDialog((state) =>
      state === current
        ? { ...state, pending: true, outcome: undefined }
        : state,
    );
    try {
      const idempotencyKey = idempotencyKeyFor(
        `review-date|${current.entryId}|${current.value ?? "null"}`,
      );
      const result = await reviewDateKnowledgeAction({
        namespace: scene.namespaceId,
        space: scene.spaceId,
        entry: current.entryId,
        reader,
        on: current.value,
        idempotencyKey,
      });
      if (!result.ok) {
        const message =
          refusalText(t, result) ??
          t("web.library.client.reviewDateFailed", { brand: t("brand") });
        if (result.code !== "unavailable") {
          attemptRef.current = undefined;
          router.refresh();
        }
        setReviewDateDialog((state) =>
          state?.entryId === current.entryId
            ? {
                ...state,
                pending: false,
                outcome: {
                  kind: result.code === "unavailable" ? "unknown" : "refused",
                  message,
                },
              }
            : state,
        );
        return;
      }
      attemptRef.current = undefined;
      setReviewDateDialog(undefined);
      const currentPath =
        currentEntry && currentEntry.id === current.entryId
          ? [...(currentEntry.canonicalPath ?? []), currentEntry.slug ?? ""]
              .filter(Boolean)
              .join("/")
          : "";
      if (
        result.value.path &&
        currentPath &&
        result.value.path.toLowerCase() !== currentPath.toLowerCase()
      ) {
        setLeaving("away");
        navigate(entryRouteHref(result.value.path));
      } else {
        router.refresh();
      }
    } catch {
      setReviewDateDialog((state) =>
        state?.entryId === current.entryId
          ? {
              ...state,
              pending: false,
              outcome: {
                kind: "unknown",
                message: t("web.library.client.reviewDateFailed", {
                  brand: t("brand"),
                }),
              },
            }
          : state,
      );
    }
  }

  async function startNotMe(
    entryId: string,
    target: NotMeTarget,
    entryPath: string,
  ) {
    if (
      takeBackRef.current ||
      decisionOutcomes.locked(entryTakeBackDecisionId(entryId))
    )
      return undefined;
    takeBackRef.current = true;
    try {
      const result = await notMeKnowledgeAction({
        namespace: scene.namespaceId,
        space: scene.spaceId,
        entry: entryId,
        reader,
        target,
        phase: "preview",
        idempotencyKey: newIdempotencyKey(),
      });
      if (!result.ok) {
        const failure = finishWriteFailure(
          result,
          notMeMessages.unavailable,
          true,
        );
        const message = failure?.message ?? notMeMessages.unavailable;
        if (result.code !== "unavailable") {
          keepPendingReceipt({
            target: currentReceiptTarget,
            value: { tone: "warning", title: message },
          });
        }
        return message;
      }
      if (result.value.kind !== "preview") {
        return notMeMessages.unavailable;
      }
      const confirmKey = newIdempotencyKey();
      setTakeBackDialog({
        namespace: scene.namespaceId,
        space: scene.spaceId,
        entryId,
        entryPath,
        reader,
        target,
        confirmKey,
        effects: result.value.items,
        pending: false,
      });
    } catch {
      return notMeMessages.unavailable;
    } finally {
      takeBackRef.current = false;
    }
    return undefined;
  }

  async function confirmNotMe() {
    if (
      !takeBackDialog ||
      takeBackRef.current ||
      (takeBackDialog.target.kind === "mark" &&
        (!canEditHere || notKeptVersion))
    )
      return;
    const current = takeBackDialog;
    const decisionId = entryTakeBackDecisionId(current.entryId);
    if (decisionOutcomes.locked(decisionId)) return;
    takeBackRef.current = true;
    setTakeBackDialog((state) =>
      state === current
        ? { ...state, pending: true, outcome: undefined }
        : state,
    );
    try {
      const key = newIdempotencyKey();
      const result = await decisionOutcomes.run(
        decisionId,
        key,
        () =>
          notMeKnowledgeAction({
            namespace: current.namespace,
            space: current.space,
            entry: current.entryId,
            reader: current.reader,
            target: current.target,
            phase: "confirm",
            preview: [...current.effects],
            idempotencyKey: key,
          }),
        entryTakeBackOutcomeId(current.entryId, current.target),
      );
      if (!result || result === "accepted") {
        if (result === "accepted") {
          setTakeBackDialog(undefined);
        } else {
          setTakeBackDialog((state) =>
            state?.confirmKey === current.confirmKey
              ? { ...state, pending: false }
              : state,
          );
        }
        router.refresh();
        return;
      }
      if (!result.ok) {
        const message = refusalText(t, result) ?? notMeMessages.unavailable;
        attemptRef.current = undefined;
        setTakeBackDialog(undefined);
        keepPendingReceipt({
          target: currentReceiptTarget,
          value: { tone: "warning", title: message },
        });
        setReceipt({ tone: "warning", title: message });
        router.refresh();
        return;
      }
      if (result.value.kind === "preview-changed") {
        if (result.value.items) {
          const items = result.value.items;
          const confirmKey = newIdempotencyKey();
          setTakeBackDialog((state) =>
            state?.confirmKey === current.confirmKey
              ? {
                  ...state,
                  effects: items,
                  confirmKey,
                  pending: false,
                  outcome: {
                    kind: "refused",
                    message: notMeMessages.previewChanged,
                  },
                }
              : state,
          );
          return;
        }
        attemptRef.current = undefined;
        setTakeBackDialog(undefined);
        keepPendingReceipt({
          target: currentReceiptTarget,
          value: { tone: "warning", title: notMeMessages.previewChanged },
        });
        setReceipt({ tone: "warning", title: notMeMessages.previewChanged });
        router.refresh();
        return;
      }
      if (result.value.kind !== "done") {
        setTakeBackDialog((state) =>
          state?.confirmKey === current.confirmKey
            ? {
                ...state,
                pending: false,
                outcome: { kind: "failed", message: notMeMessages.unavailable },
              }
            : state,
        );
        return;
      }
      attemptRef.current = undefined;
      setTakeBackDialog(undefined);
      const nextHref =
        current.target.kind === "mark"
          ? entryRouteHref(result.value.path)
          : `${entryRouteHref(result.value.path)}/history`;
      if (
        current.entryPath &&
        result.value.path.toLowerCase() !== current.entryPath.toLowerCase()
      ) {
        setLeaving("away");
        navigate(nextHref);
      } else {
        router.refresh();
      }
    } catch (error) {
      const answer = thrownWrite(error);
      const message =
        "messageKey" in answer
          ? (refusalText(t, answer) ?? notMeMessages.unavailable)
          : notMeMessages.unavailable;
      setTakeBackDialog((state) =>
        state?.confirmKey === current.confirmKey
          ? { ...state, pending: false, outcome: { kind: "refused", message } }
          : state,
      );
    } finally {
      takeBackRef.current = false;
    }
  }

  function handleHistoryDialog(next: EntryHistoryDialog) {
    if (next === "not-me") {
      if (!currentEntry || !historySelection?.mayTakeBack) return;
      const entryPath = [
        ...(currentEntry.canonicalPath ?? []),
        currentEntry.slug ?? currentEntry.id,
      ].join("/");
      void startNotMe(
        currentEntry.id,
        { kind: "version", version: historySelection.n },
        entryPath,
      ).then((failure) => {
        if (failure) setReceipt({ tone: "warning", title: failure });
      });
      return;
    }
    if (next === "erase") {
      if (!hasEraseAuthority || !currentEntry || currentEntry.proposed || gone)
        return;
      openErase("erase", {
        kind: "entry",
        entryId: currentEntry.id,
        name: currentEntry.name,
      });
      return;
    }
    if (next === "erase-version") {
      if (
        !hasEraseAuthority ||
        !currentEntry ||
        !historySelection ||
        historySelection.kind === "erased" ||
        historySelection.kind === "removed"
      ) {
        return;
      }
      openErase("erase-version", {
        kind: "version",
        entryId: currentEntry.id,
        version: historySelection.n,
        name: currentEntry.name,
      });
      return;
    }
    setDialog(next);
  }

  function openErase(next: EntryDialog, target: EraseTarget) {
    if (sendingErase) return;
    const scopeKey = viewStateKey(
      reader,
      scene.namespaceId,
      scene.spaceId,
      target.kind,
      target.kind === "proposal" ? target.proposalUuid : target.entryId,
      target.kind === "version" ? target.version : undefined,
    );
    const attempt = eraseAttempts.get(scopeKey);
    const review = attempt?.review ?? {
      target,
      scopeKey,
      key: newIdempotencyKey(),
      generation: 0,
    };
    setEraseReview(review);
    setEraseWrite(attempt ? "unknown" : undefined);
    setDialog(next);
    if (attempt) return;

    function showPreview(preview: EraseKnowledgePreview | null) {
      setEraseReview((current) =>
        current?.key === review.key ? { ...current, preview } : current,
      );
    }
    void sendErase(
      target,
      {
        namespace: scene.namespaceId,
        space: scene.spaceId,
        reader,
        idempotencyKey: newIdempotencyKey(),
      },
      { confirm: false },
    ).then(
      (result) => {
        showPreview(
          result.ok && result.value.outcome === "preview" ? result.value : null,
        );
      },
      () => {
        showPreview(null);
      },
    );
  }

  function openProposalErase(
    proposalUuid: string,
    name: string,
    requestKey?: string,
  ) {
    if (!hasEraseAuthority) return;
    openErase("erase-proposal", {
      kind: "proposal",
      proposalUuid,
      name,
      requestKey,
    });
  }

  function proposalEraseAction(proposal: ReviewProposal) {
    if (!hasEraseAuthority || proposal.erasure || proposal.erasedAt)
      return undefined;
    if (proposal.changes.length !== 1) return undefined;
    const [only] = proposal.changes;
    if (!only?.erasable || !only.proposalUuid || !only.eraseTargetName)
      return undefined;
    const { proposalUuid, eraseTargetName } = only;
    return (
      <Button
        variant="secondary"
        size={phone ? "touch" : "lg"}
        onClick={() => {
          openProposalErase(proposalUuid, eraseTargetName, proposal.id);
        }}
      >
        {t("web.library.client.eraseForGoodAction")}
      </Button>
    );
  }

  function changeEraseAction(change: ReviewChange) {
    if (
      !hasEraseAuthority ||
      change.erasure ||
      !change.erasable ||
      !change.proposalUuid ||
      !change.eraseTargetName
    ) {
      return undefined;
    }
    const { proposalUuid, eraseTargetName } = change;
    return (
      <Button
        variant="secondary"
        size={phone ? "touch" : "md"}
        onClick={() => {
          const ownerId = mergedProposals.find((p) =>
            p.changes.some((item) => item.id === change.id),
          )?.id;
          openProposalErase(proposalUuid, eraseTargetName, ownerId);
        }}
      >
        {t("web.library.client.eraseForGoodAction")}
      </Button>
    );
  }

  function keepDecided(
    proposal: ReviewProposal,
    changeId: string,
    decision: Decision,
  ) {
    // The refreshed list carries no bodies; keep the ones loaded before the decision so the settled preview still shows them.
    setSettledBodies((prev) => rememberBodies(resolved.root, new Map(prev)));
    setSettledProposals((prev) => ({ ...prev, [proposal.id]: proposal }));
    setSettledRoots((prev) => ({ ...prev, [proposal.id]: resolved.root }));
    setLocalDecisions((previous) => ({
      ...previous,
      [changeId]: {
        ...decision,
        recordedBy: { reviewer: { kind: "person", ...viewer }, at: today },
      },
    }));
  }

  async function approveEdited(
    { draft, base }: EditorSession,
    { changeId, hash, stepUpHref }: ProposalEdit,
  ): Promise<GoalDecisionResult> {
    const changes = proposalChanges(t, draft, base);
    if (!changes.ok) return { kind: "refused", message: changes.error };
    const outcome = await approveProposalAction({
      namespace: scene.namespaceId,
      space: scene.spaceId,
      proposal: changeId,
      hash,
      idempotencyKey: idempotencyKeyFor(
        `edit|${changeId}|${hash}|${JSON.stringify(changes.edit)}`,
      ),
      reader,
      edit: changes.edit,
    });
    if (!outcome.ok) {
      return finishWriteFailure(
        outcome,
        t("web.library.client.decisionFailed", { brand: t("brand") }),
        true,
      );
    }
    attemptRef.current = undefined;
    const answer = outcome.value;
    if (answer.kind === "waiting") {
      const confirmHref = signInHref(stepUpHref);
      if (!confirmHref) {
        router.refresh();
        return { kind: "pending", message: refusalText(t, answer) };
      }
      releaseLeaveGuard();
      skipUnloadRef.current = true;
      setDialog(undefined);
      leaveEditorFor(() => {
        navigate(confirmHref);
      });
      return undefined;
    }
    releaseLeaveGuard();
    setDialog(undefined);
    const warning: BannerReceipt | undefined = answer.removed?.length
      ? { tone: "warning", title: answer.removed.join(" ") }
      : undefined;
    const proposal = review?.proposals.find((item) =>
      item.changes.some((change) => change.id === changeId),
    );
    const decided = proposal?.changes.find((change) => change.id === changeId);
    if (proposal && decided) {
      keepDecided(
        changes.edit
          ? withEdit(proposal, changeId, draft, changes.edit)
          : proposal,
        changeId,
        {
          kind: "approved",
          edited: changes.edit ? true : undefined,
          revision: changeRevision(decided),
        },
      );
    }
    leaveEditorFor(() => {
      setReceipt(warning);
      router.refresh();
    });
    return undefined;
  }

  async function runPublish(
    submitted: EditorSession,
  ): Promise<GoalDecisionResult | undefined> {
    if (submitted.pendingConflict || blocked) return undefined;
    if (submitted.proposal) {
      return revisedRead
        ? undefined
        : approveEdited(submitted, submitted.proposal);
    }

    setPublishProposalKey(undefined);
    const isSameSession = (
      current: EditorSession | undefined,
      expected: EditorSession,
    ) =>
      Boolean(
        current &&
        current.creating === expected.creating &&
        current.recordId === expected.recordId &&
        current.version === expected.version,
      );
    const isUnchangedDraft = (
      current: EditorSession | undefined,
      expected: EditorSession,
    ) =>
      Boolean(
        current &&
        isSameSession(current, expected) &&
        !hasDraftChanges(current.draft, expected.draft),
      );

    const changed = draftChanges(submitted.draft, submitted.base);
    const folderChanged = !submitted.creating && changed.folder;

    const isKeptCreate = Boolean(
      submitted.creating && submitted.replacedRemoved,
    );
    let builtPath = "";
    let writePath = "";
    const takenPaths = new Set(
      isKeptCreate
        ? allEntries.map((item) =>
            [...(item.canonicalPath ?? []), item.slug ?? item.id]
              .join("/")
              .toLowerCase(),
          )
        : [],
    );
    if (submitted.replacedRemoved?.path) {
      takenPaths.add(submitted.replacedRemoved.path.toLowerCase());
    }
    if (submitted.creating) {
      const built = buildEntryPath(t, submitted.draft);
      if (!built.ok) {
        return { kind: "refused", message: built.error };
      }
      builtPath = built.path;
    }

    const marker = publishMarker(submitted, builtPath, isKeptCreate);
    if (attemptRef.current?.marker !== marker) {
      attemptRef.current = { marker, keys: new Map() };
    }
    const attempt = attemptRef.current;
    if (submitted.creating) {
      if (isKeptCreate) {
        writePath =
          attempt.keptPath ?? nextFreeEntryPath(builtPath, takenPaths);
        attempt.keptPath = writePath;
      } else {
        writePath = builtPath;
      }
    }
    const idempotencyKey = idempotencyKeyFor(
      marker,
      isKeptCreate ? `path:${writePath}` : "key",
    );

    let moveTo = "";
    if (folderChanged) {
      const folder = resolveFolderSegments(t, submitted.draft);
      if (!folder.ok) return { kind: "refused", message: folder.error };
      const leaf =
        (submitted.base.path ?? submitted.recordId).split("/").at(-1) ??
        submitted.recordId;
      moveTo = folder.segments.length
        ? `${folder.segments.join("/")}/${leaf}`
        : leaf;
    }

    const filesChanged = changed.removedFiles || changed.newFile;
    if (
      !submitted.creating &&
      !changed.name &&
      !changed.summary &&
      !changed.body &&
      !folderChanged &&
      !filesChanged
    ) {
      return {
        kind: "refused",
        message: t("web.library.client.noChanges"),
      };
    }

    const fieldEdits = {
      ...(changed.name ? { name: submitted.draft.name.trim() } : {}),
      ...(changed.summary ? { summary: submitted.draft.summary.trim() } : {}),
      ...(changed.body ? { content: submitted.draft.body } : {}),
      ...(filesChanged
        ? {
            files: [
              ...(submitted.draft.attachments ?? []).flatMap(
                ({ id }) => id ?? [],
              ),
              ...(submitted.draft.attachmentFile
                ? [
                    {
                      name: submitted.draft.attachmentFile.name,
                      size: submitted.draft.attachmentFile.size,
                    },
                  ]
                : []),
            ],
          }
        : {}),
    };
    if (contributor && folderChanged && filesChanged) {
      return {
        kind: "refused",
        message: t("web.library.client.moveAndFilesApart"),
      };
    }

    const newEntry = {
      reader,
      namespace: scene.namespaceId,
      space: scene.spaceId,
      name: submitted.draft.name.trim(),
      summary: submitted.draft.summary.trim(),
      content: submitted.draft.body,
      ...(submitted.draft.attachmentFile
        ? {
            files: [
              {
                name: submitted.draft.attachmentFile.name,
                size: submitted.draft.attachmentFile.size,
              },
            ],
          }
        : {}),
    };
    let result: Awaited<ReturnType<typeof editEntryAction>>;
    try {
      result = submitted.creating
        ? await writeEntryAction({
            ...newEntry,
            path: writePath,
            idempotencyKey,
          })
        : folderChanged
          ? await moveEntryAction({
              reader,
              namespace: scene.namespaceId,
              space: scene.spaceId,
              entry: submitted.recordId,
              targetKey: submitted.recordKey,
              targetPath: submitted.base.path,
              version: submitted.version,
              to: moveTo,
              contributor,
              ...fieldEdits,
              idempotencyKey,
              editIdempotencyKey: idempotencyKeyFor(marker, "edit"),
            })
          : await editEntryAction({
              reader,
              namespace: scene.namespaceId,
              space: scene.spaceId,
              entry: submitted.recordId,
              version: submitted.version,
              ...fieldEdits,
              idempotencyKey,
            });
    } catch (error) {
      setUnansweredMarker(marker);
      if (
        submitted.draft.attachmentFile &&
        (isBrowserOffline() || isDroppedConnection(error))
      ) {
        setDialog(undefined);
        setPublishOutcome(undefined);
        setPublishProposalKey(undefined);
        setAttachmentUpload({
          phase: "failed",
          received: attempt.uploaded?.received ?? 0,
          code: "network",
        });
        return undefined;
      }
      throw error;
    }

    if (
      isKeptCreate &&
      !result.ok &&
      result.code === "knowledge.path_taken" &&
      !result.requestKey &&
      !hasAncestorConflict(writePath, takenPaths)
    ) {
      const refusedPaths = new Set(takenPaths);
      for (
        let tries = 1;
        tries < maxRecoveryPathAttempts &&
        !result.ok &&
        result.code === "knowledge.path_taken" &&
        !result.requestKey;
        tries += 1
      ) {
        if (!isSameSession(latestEditorRef.current, submitted)) {
          return undefined;
        }
        refusedPaths.add(writePath.toLowerCase());
        const nextPath = nextFreeEntryPath(builtPath, refusedPaths);
        if (nextPath.toLowerCase() === writePath.toLowerCase()) break;
        writePath = nextPath;
        attempt.keptPath = writePath;
        try {
          result = await writeEntryAction({
            ...newEntry,
            path: writePath,
            idempotencyKey: idempotencyKeyFor(marker, `path:${writePath}`),
          });
        } catch (error) {
          setUnansweredMarker(marker);
          throw error;
        }
      }
    }

    if (!result.ok && submitted.draft.attachmentFile && isFileRefusal(result)) {
      attemptRef.current = undefined;
      setDialog(undefined);
      setPublishOutcome(undefined);
      setPublishProposalKey(undefined);
      setAttachmentUpload({
        phase: "refused",
        received: 0,
        status: result.status,
        code: result.code,
        detail: result.detail,
      });
      return undefined;
    }

    let settled: Awaited<ReturnType<typeof settleUpload>>;
    try {
      settled = await settleUpload(result, submitted, marker);
    } catch (error) {
      setUnansweredMarker(marker);
      throw error;
    }

    setReceipt((shown) => (shown?.refusal ? undefined : shown));

    if (!settled.ok) {
      setUnansweredMarker(settled.code === "unavailable" ? marker : undefined);
      if (!isSameSession(latestEditorRef.current, submitted)) {
        return undefined;
      }
      // The attempt stays (unless non-retryable) and the modal closes so the row shows its reason.
      if (settled.code === "upload_failed") {
        setDialog(undefined);
        setPublishOutcome(undefined);
        setPublishProposalKey(undefined);
        return undefined;
      }
      if (
        settled.code === "knowledge.path_taken" &&
        "requestKey" in settled &&
        settled.requestKey
      ) {
        setPublishProposalKey(settled.requestKey);
      }
      return finishWriteFailure(
        settled,
        t("web.library.client.saveFailed", { brand: t("brand") }),
      );
    }

    const readAttempt = () => attemptRef.current;
    const previousAttempt = readAttempt();
    attemptRef.current = undefined;
    setUnansweredMarker(undefined);

    if (settled.value.kind === "moved-partial") {
      const current = latestEditorRef.current;
      if (!current || !isSameSession(current, submitted)) {
        router.refresh();
        return undefined;
      }
      const {
        path,
        version,
        error,
        errorKey,
        conflict,
        status,
        code,
        retryable,
      } = settled.value;
      const errorText = refusalText(t, {
        detail: error,
        messageKey: errorKey,
      });
      const base = {
        ...current.base,
        path,
        folder: submitted.draft.folder,
        folderPath: submitted.draft.folderPath,
      };
      const nextSession = receiveConflict(
        { ...current, version, base },
        conflict,
        submitted.draft,
      );
      if (
        submitted.draft.attachmentFile &&
        (code || status !== undefined || error)
      ) {
        const received =
          previousAttempt?.uploaded?.received ??
          attempt.uploaded?.received ??
          0;
        if (retryable && previousAttempt) {
          const nextMarker = publishMarker(nextSession, "", false);
          const nextKeys = new Map<string, string>();
          const editKey = previousAttempt.keys.get("edit");
          if (editKey) nextKeys.set("key", editKey);
          for (const [k, v] of previousAttempt.keys) {
            if (k.startsWith("report:")) nextKeys.set(k, v);
          }
          attemptRef.current = {
            marker: nextMarker,
            keys: nextKeys,
            uploaded: previousAttempt.uploaded,
          };
        }
        setAttachmentUpload({
          phase: retryable ? "failed" : "refused",
          received,
          status,
          code,
          detail: error,
        });
      } else {
        setAttachmentUpload((previous) =>
          previous?.phase === "sending"
            ? { phase: "chosen", received: 0 }
            : previous,
        );
      }
      setEditor((active) =>
        isSameSession(active, submitted) && active ? nextSession : active,
      );
      syncDraftFor(nextSession);
      setDialog(undefined);
      setReceipt(
        errorText
          ? {
              tone: "warning",
              title: errorText,
              refusal: true,
            }
          : undefined,
      );
      router.refresh();
      return undefined;
    }

    if (settled.value.kind === "removed") {
      const current = latestEditorRef.current;
      if (!isSameSession(current, submitted)) return undefined;
      setDialog(undefined);
      setAttachmentUpload((previous) =>
        previous?.phase === "sending"
          ? { phase: "chosen", received: 0 }
          : previous,
      );
      const removed = {
        who: settled.value.who,
        date: settled.value.date,
      };
      setEditor((active) =>
        isSameSession(active, submitted) && active
          ? {
              ...active,
              pendingConflict: undefined,
              pendingRemoved: removed,
            }
          : active,
      );
      router.refresh();
      return undefined;
    }

    if (settled.value.kind === "conflict") {
      const current = latestEditorRef.current;
      if (!current || !isSameSession(current, submitted)) return undefined;
      setDialog(undefined);
      setAttachmentUpload((previous) =>
        previous?.phase === "sending"
          ? { phase: "chosen", received: 0 }
          : previous,
      );
      const nextSession = receiveConflict(
        current,
        settled.value,
        submitted.draft,
      );
      setEditor((active) =>
        isSameSession(active, submitted) && active ? nextSession : active,
      );
      if (settled.value.merged !== undefined) {
        syncDraftFor(nextSession);
      }
      return undefined;
    }

    if (settled.value.kind === "proposed") {
      const closesEditor = isUnchangedDraft(latestEditorRef.current, submitted);
      if (closesEditor) {
        clearDraftFor(submitted.creating, submitted.recordId);
        await leaveBackStep();
        releaseLeaveGuard();
        skipUnloadRef.current = true;
        setEditor(undefined);
        setDialog(undefined);
        setAttachmentUpload(undefined);
      } else {
        setAttachmentUpload((previous) =>
          previous?.phase === "sending"
            ? { phase: "chosen", received: 0 }
            : previous,
        );
      }
      const backHref = submitted.creating
        ? folderHref
        : entryRouteHref(submitted.base.path);
      applyProposedReceipt(settled.value, {
        backHref,
        creating: submitted.creating,
        destination: closesEditor
          ? submitted.creating
            ? {
                href: entryRouteHref(settled.value.entry?.path ?? writePath),
                entryId: settled.value.entry?.id,
              }
            : submitted.base.path
              ? { href: backHref, entryId: submitted.recordId }
              : undefined
          : undefined,
      });
      return undefined;
    }

    const current = latestEditorRef.current;
    if (!isUnchangedDraft(current, submitted)) {
      if (current && isSameSession(current, submitted)) {
        const saved = settled.value;
        const nextSession: EditorSession = {
          ...current,
          creating: false,
          recordId: saved.id,
          version: saved.version,
          draft: ontoSavedFiles(
            current.draft,
            submitted.draft,
            saved.attachments,
          ),
          base: {
            ...submitted.draft,
            path: saved.path,
            attachments: saved.attachments,
            attachmentFile: undefined,
          },
          pendingConflict: undefined,
          pendingRemoved: undefined,
        };
        setEditor((active) =>
          isSameSession(active, submitted) && active ? nextSession : active,
        );
        if (submitted.creating && saved.id !== "new") {
          clearDraftFor(true, "new");
        }
        syncDraftFor(nextSession);
        setAttachmentUpload(undefined);
        setReceipt({
          tone: saved.removed.length > 0 ? "warning" : "success",
          title:
            saved.removed.length > 0
              ? saved.removed.join(" ")
              : t("web.library.client.savedEarlier"),
        });
      } else {
        keepPendingReceipt(undefined);
      }
      router.refresh();
      return undefined;
    }

    clearDraftFor(submitted.creating, submitted.recordId);
    await leaveBackStep();
    releaseLeaveGuard();
    skipUnloadRef.current = true;
    setEditor(undefined);
    setDialog(undefined);
    setAttachmentUpload(undefined);
    navigateToEntryTarget(settled.value);
    return undefined;
  }

  async function submitPublish(run: () => Promise<GoalDecisionResult>) {
    if (publishingRef.current) return;
    publishingRef.current = true;
    setPublishOutcome({ kind: "pending" });
    setPublishProposalKey(undefined);
    try {
      setPublishOutcome(await run());
    } catch {
      setPublishOutcome({ kind: "unknown" });
    } finally {
      publishingRef.current = false;
    }
  }

  function applyKeepAsNew() {
    const current = latestEditorRef.current;
    if (!current) return;
    const base: Draft = {
      folder: current.draft.folder,
      folderPath: current.draft.folderPath,
      name: "",
      summary: "",
      body: "",
      rule: false,
    };
    const nextSession: EditorSession = {
      sessionId: nextSessionId(),
      creating: true,
      recordId: "new",
      version: 1,
      base,
      draft: {
        ...current.draft,
        rule: false,
        attachments: undefined,
      },
      replacedRemoved: {
        id: current.recordId,
        path: current.base.path,
      },
    };
    setEditor(nextSession);
    syncDraftFor(nextSession);
    attemptRef.current = undefined;
    setUnansweredMarker(undefined);
  }

  const isErasing =
    dialog === "erase" ||
    dialog === "erase-version" ||
    dialog === "erase-proposal";
  const confirmation:
    ReactElement<ComponentProps<typeof EntryConfirmation>> | undefined =
    dialog &&
    ((isErasing && eraseTarget) ||
      dialog === "discard" ||
      dialog === "replace-new-draft" ||
      ((editor ||
        dialog === "restore" ||
        (dialog === "remove" && removeTarget)) &&
        confirmationBaseDraft &&
        confirmationDraft)) ? (
      <EntryConfirmation
        {...scene}
        webBase={webBase}
        recordId={
          isErasing && eraseTarget
            ? eraseTarget.kind === "proposal"
              ? eraseTarget.proposalUuid
              : eraseTarget.entryId
            : dialog === "remove" && removeTarget
              ? removeTarget.entryId
              : (editor?.recordId ?? currentEntry?.id ?? "entry")
        }
        revision={
          isErasing && eraseTarget
            ? eraseTarget.kind === "version"
              ? eraseTarget.version
              : 1
            : dialog === "remove" && removeTarget
              ? removeTarget.version
              : dialog === "restore" &&
                  restoreAttempt &&
                  restoreAttempt.entryId === currentEntry?.id &&
                  restoreAttempt.from ===
                    (historySelection?.kind === "removed"
                      ? (historySelection.from ?? historySelection.n)
                      : (historySelection?.n ?? 1))
                ? restoreAttempt.version
                : (editor?.version ??
                  (resolved.mode === "entry"
                    ? resolved.version
                    : resolved.mode === "history"
                      ? resolved.currentVersion
                      : undefined) ??
                  1)
        }
        dialog={dialog}
        canErase={hasEraseAuthority}
        erasePreview={
          isErasing && eraseReview
            ? {
                scopeKey: eraseReview.scopeKey,
                generation: eraseReview.generation,
                loading: eraseReview.preview === undefined,
                items: eraseReview.preview?.items,
                changed: eraseReview.changed,
                nameMismatch: eraseReview.nameMismatch,
              }
            : undefined
        }
        emailOffered={emailOffered}
        onlyVersion={liveOnlyVersion}
        entryRemoved={Boolean(currentEntry?.removed)}
        waitingChanges={waitingChanges?.count}
        waitingAuthors={waitingChanges?.authors}
        replaceDraftTitle={savedNewDraft?.name?.trim() || undefined}
        disabled={
          isErasing
            ? false
            : !canWrite &&
              dialog !== "discard" &&
              dialog !== "replace-new-draft"
        }
        spaceName={spaceName}
        creating={editor?.creating}
        entryLinks={entryLinks}
        incoming={
          dialog === "remove" && currentEntry
            ? knowledgeBacklinks(currentEntry, allEntries, format.compare).map(
                ({ id, name }) => ({
                  id,
                  title: name,
                  folder: folderByEntryId.get(id) ?? rootName,
                }),
              )
            : undefined
        }
        name={
          isErasing && eraseTarget
            ? eraseTarget.name
            : editor?.draft.name ||
              confirmationBaseDraft?.name ||
              t("web.library.client.entryFallback")
        }
        base={editor?.proposal?.inForce ?? confirmationBaseDraft ?? emptyDraft}
        draft={confirmationDraft ?? emptyDraft}
        review={
          editor?.proposal && {
            textKey: readFirstKey(
              editor.proposal.changeId,
              editor.proposal.hash,
              JSON.stringify(proposalChanges(t, editor.draft, editor.base)),
            ),
            verb: t(
              editor.draft.rule || editor.proposal.inForce.rule
                ? "web.library.confirm.continueApproval"
                : "web.library.confirm.approve",
            ),
            limit: editedRuleLimit,
          }
        }
        version={
          dialog === "erase-proposal" || dialog === "erase"
            ? undefined
            : dialog === "erase-version" &&
                resolved.mode === "history" &&
                eraseTarget?.kind === "version"
              ? resolved.versions.find((item) => item.n === eraseTarget.version)
              : historySelection
        }
        phone={phone}
        contributor={contributor && !editor?.proposal}
        refusalAction={
          publishProposalKey
            ? {
                label: t("web.library.confirm.openProposal", {
                  request: publishProposalKey,
                }),
                onClick: () => {
                  const href = basedRouteHref(webBase, "request", {
                    namespace: scene.namespace,
                    space: scene.spaceSlug,
                    key: publishProposalKey,
                  });
                  if (!href) return;
                  setDialog(undefined);
                  setPublishProposalKey(undefined);
                  navigate(href);
                },
              }
            : undefined
        }
        publish={
          !contributor || sendingPublish || editor?.proposal
            ? {
                outcome: publishOutcome,
                submit: (run) => {
                  void submitPublish(run);
                },
              }
            : undefined
        }
        ruleLimit={{ used: 0, max: 0 }}
        onClose={() => {
          if (publishingRef.current || sendingRemove || erasingRef.current)
            return;
          if (dialog === "discard") clearBackTarget();
          setDialog(undefined);
          setRemoveTarget(undefined);
          setRemoveWrite(undefined);
          setEraseReview(undefined);
          setEraseWrite(undefined);
          setPendingLeave(undefined);
          if (dialog === "publish") {
            setPublishOutcome(undefined);
            setPublishProposalKey(undefined);
          }
        }}
        onConfirm={async (_, { confirmationName }) => {
          if (dialog === "replace-new-draft") {
            applyKeepAsNew();
            setDialog(undefined);
            return undefined;
          }
          if (dialog === "discard") {
            if (editor && !editor.proposal) {
              clearDraftFor(editor.creating, editor.recordId);
            }
            await leaveBackStep(pendingLeave === undefined);
            const nextLeave = pendingLeave;
            setPendingLeave(undefined);
            setEditor(undefined);
            setDialog(undefined);
            setAttachmentUpload(undefined);
            attemptRef.current = undefined;
            setUnansweredMarker(undefined);
            releaseLeaveGuard();
            if (nextLeave) {
              if ("href" in nextLeave) {
                keepPendingReceipt(undefined);
                skipUnloadRef.current = true;
                setLeaving("away");
                if (nextLeave.proceed) nextLeave.proceed();
                else navigate(nextLeave.href);
              } else {
                navigateToLocation(nextLeave);
              }
            }
            return undefined;
          }

          if (isErasing) {
            if (
              !eraseReview ||
              eraseReview.preview === undefined ||
              confirmationName === undefined ||
              !hasEraseAuthority ||
              erasingRef.current
            )
              return undefined;
            const { target: eraseTarget, scopeKey, key, preview } = eraseReview;
            const held = eraseAttempts.get(scopeKey);
            const name = held?.name ?? confirmationName;
            const holdAttempt = () => {
              setEraseAttempts((attempts) =>
                new Map(attempts).set(scopeKey, { review: eraseReview, name }),
              );
            };
            const clearAttempt = () => {
              setEraseAttempts((attempts) => {
                if (!attempts.has(scopeKey)) return attempts;
                const remaining = new Map(attempts);
                remaining.delete(scopeKey);
                return remaining;
              });
            };
            erasingRef.current = true;
            setEraseWrite("sending");
            try {
              const result = await sendErase(
                eraseTarget,
                {
                  namespace: scene.namespaceId,
                  space: scene.spaceId,
                  reader,
                  idempotencyKey: key,
                },
                { confirm: true, name, confirmation: preview?.confirmation },
              );
              if (result.ok && result.value.outcome === "preview") {
                clearAttempt();
                setEraseWrite(undefined);
                setEraseReview({
                  ...eraseReview,
                  preview: result.value,
                  generation: eraseReview.generation + 1,
                  changed: true,
                });
                return undefined;
              }
              if (!result.ok) {
                const fallbackKey =
                  eraseTarget.kind === "entry"
                    ? "web.library.client.eraseEntryFailed"
                    : eraseTarget.kind === "version"
                      ? "web.library.client.eraseVersionFailed"
                      : "web.library.client.eraseProposalFailed";
                const failure = finishWriteFailure(
                  result,
                  t(fallbackKey, { brand: t("brand") }),
                  true,
                );
                const nameMismatch =
                  result.code === "knowledge.confirm_mismatch";
                if (failure?.kind === "unknown" || (held && !nameMismatch)) {
                  holdAttempt();
                  setEraseWrite("unknown");
                  return { kind: "unknown", message: failure?.message };
                }
                if (nameMismatch) clearAttempt();
                setEraseReview({
                  ...eraseReview,
                  changed: false,
                  nameMismatch,
                  key: newIdempotencyKey(),
                });
                setEraseWrite(undefined);
                return failure;
              }
              const answer = result.value;
              if (answer.outcome !== "done") return undefined;
              clearAttempt();
              setEraseWrite(undefined);
              setDialog(undefined);
              setEraseReview(undefined);
              if (eraseTarget.kind === "entry") {
                forgetRecentVisits(reader, scene.namespaceId, [
                  eraseTarget.entryId,
                ]);
                setLeaving("away");
                showReceipt(
                  knowledgeBase,
                  {
                    tone: "success",
                    title: t("web.library.client.entryErased"),
                    detail: answer.notice || undefined,
                    keeps: true,
                  },
                  undefined,
                );
                if (
                  receiptPathKey(knowledgeBase) ===
                  receiptPathKey(currentUrlPath)
                ) {
                  router.refresh();
                } else {
                  navigate(knowledgeBase);
                }
                return undefined;
              }
              if (eraseTarget.kind === "proposal") {
                const proposalReceipt: BannerReceipt = {
                  tone: "success",
                  title: t("web.library.client.proposalErased"),
                  detail: answer.notice || undefined,
                  forProposal: true,
                };
                if (
                  eraseTarget.requestKey &&
                  eraseTarget.requestKey.toLowerCase() !==
                    focusedRequestKey?.toLowerCase()
                ) {
                  const targetHref = `${knowledgeBase}?view=review&request=${encodeURIComponent(eraseTarget.requestKey)}`;
                  // Set pendingReceipt directly: receiptPathKey strips ?request= before remounting.
                  keepPendingReceipt({
                    target: receiptTarget(targetHref, undefined),
                    value: proposalReceipt,
                  });
                  navigate(targetHref);
                } else {
                  setReceipt(proposalReceipt);
                  router.refresh();
                }
                return undefined;
              }
              setReceipt({
                tone: "success",
                title: t("web.library.client.versionErased"),
                detail: answer.notice || undefined,
                versionErasedEntryId: eraseTarget.entryId,
              });
              router.refresh();
              return undefined;
            } catch (error) {
              const failure = thrownWrite(error);
              if (held || failure.kind === "unknown") {
                holdAttempt();
                setEraseWrite("unknown");
                return {
                  kind: "unknown",
                  message:
                    "messageKey" in failure
                      ? (refusalText(t, failure) ?? failure.message)
                      : undefined,
                };
              }
              setEraseReview({
                ...eraseReview,
                changed: false,
                key: newIdempotencyKey(),
              });
              setEraseWrite(undefined);
              throw error;
            } finally {
              erasingRef.current = false;
            }
          }

          if (dialog === "remove") {
            if (!removeTarget || !removeStillMatches || sendingRemove)
              return undefined;
            const key = idempotencyKeyFor(
              `remove|${removeTarget.entryId}|${String(removeTarget.version)}`,
            );
            const unconfirmed = removeWrite === "unknown";
            const attempt = attemptRef.current;
            setRemoveWrite("sending");
            try {
              const result = await removeEntryAction({
                namespace: scene.namespaceId,
                space: scene.spaceId,
                entry: removeTarget.entryId,
                version: removeTarget.version,
                idempotencyKey: key,
              });
              if (!result.ok) {
                const failure = finishWriteFailure(
                  result,
                  t("web.library.client.removeFailed", { brand: t("brand") }),
                  true,
                );
                if (unconfirmed) attemptRef.current = attempt;
                setRemoveWrite(
                  unconfirmed || failure?.kind === "unknown"
                    ? "unknown"
                    : undefined,
                );
                return failure;
              }
              attemptRef.current = undefined;
              setRemoveWrite(undefined);
              setDialog(undefined);
              setRemoveTarget(undefined);
              if (result.value.kind === "proposed") {
                applyProposedReceipt(result.value, { backHref: entryHref });
                return undefined;
              }
              if ("path" in result.value && entryHref) {
                const title =
                  result.value.removed.length > 0
                    ? result.value.removed.join(" ")
                    : t("web.library.client.entryRemoved");
                showReceipt(
                  entryHref,
                  {
                    tone:
                      result.value.removed.length > 0 ? "warning" : "success",
                    title,
                    removal: true,
                    keeps: true,
                  },
                  removeTarget.entryId,
                );
                router.refresh();
              }
              return undefined;
            } catch (error) {
              const failure = thrownWrite(error);
              setRemoveWrite(
                unconfirmed || failure.kind === "unknown"
                  ? "unknown"
                  : undefined,
              );
              if (!unconfirmed && failure.kind === "refused")
                attemptRef.current = undefined;
              throw error;
            }
          }

          if (dialog === "restore") {
            if (!currentEntry || !canWrite) return undefined;
            const from =
              historySelection?.kind === "removed"
                ? (historySelection.from ?? historySelection.n)
                : (historySelection?.n ?? 1);
            const latestVersion =
              resolved.mode === "history" ? (resolved.currentVersion ?? 1) : 1;
            const pinned =
              restoreAttemptRef.current?.entryId === currentEntry.id &&
              restoreAttemptRef.current.from === from
                ? restoreAttemptRef.current
                : {
                    entryId: currentEntry.id,
                    from,
                    version: latestVersion,
                    key: newIdempotencyKey(),
                  };
            restoreAttemptRef.current = pinned;
            setRestoreAttempt(pinned);
            const result = await restoreEntryAction({
              namespace: scene.namespaceId,
              space: scene.spaceId,
              entry: pinned.entryId,
              from: pinned.from,
              version: pinned.version,
              idempotencyKey: pinned.key,
            });
            if (!result.ok) {
              if (result.code !== "unavailable") {
                restoreAttemptRef.current = undefined;
                setRestoreAttempt(undefined);
              }
              return finishWriteFailure(
                result,
                t("web.library.client.restoreFailed", { brand: t("brand") }),
                true,
              );
            }
            attemptRef.current = undefined;
            restoreAttemptRef.current = undefined;
            setRestoreAttempt(undefined);
            setDialog(undefined);
            if (result.value.kind === "proposed") {
              applyProposedReceipt(result.value, { backHref: entryHref });
              return undefined;
            }
            navigateToEntryTarget(
              result.value,
              t("web.library.client.restoredFrom", { version: pinned.from }),
            );
            return undefined;
          }

          if (!editor || editor.pendingConflict || blocked) return undefined;
          return runPublish(editor);
        }}
      />
    ) : undefined;

  const confirmationPresence = (
    <ConfirmDialogPresence
      selection={confirmation}
      presentation={({ props: { dialog: activeDialog } }) =>
        phone &&
        (activeDialog === "discard" ||
          activeDialog === "replace-new-draft" ||
          activeDialog === "publish" ||
          activeDialog === "restore" ||
          activeDialog === "remove" ||
          activeDialog.startsWith("erase"))
          ? "sheet"
          : "dialog"
      }
    >
      {(modal, presence) => cloneElement(modal, { presence })}
    </ConfirmDialogPresence>
  );

  const hasPageNotice = Boolean(
    notKeptVersion ||
    draftCheckFailed ||
    (olderVersion && entryHref) ||
    receipt ||
    copiedMessage ||
    manualCopy,
  );
  const hasBanner = filled(hostBanner) || hasPageNotice;
  const spaceBanner = hasBanner ? (
    <>
      {hostBanner}
      {draftCheckFailed && savedDraftOpeningKey && (
        <Notice
          role="status"
          tone="warning"
          action={{
            label: t("web.library.client.draftCheckRetry"),
            onClick: () => {
              setReaderDraftCheck({
                key: savedDraftOpeningKey,
                status: "checking",
              });
              setDraftCheckAttempt((n) => n + 1);
            },
          }}
        >
          {t("web.library.client.draftCheckFailed")}
        </Notice>
      )}
      {notKeptVersion && (
        <Banner
          tone="neutral"
          icon={History}
          title={t("web.library.client.versionNotKept", {
            version: notKeptVersion.requested,
          })}
        >
          {t("web.library.client.readingCurrentVersion", {
            version: notKeptVersion.current,
          })}
        </Banner>
      )}
      {olderVersion && entryHref && (
        <Notice variant="tinted" tone="info">
          {t("web.library.client.viewingVersion", {
            version: olderVersion.viewing,
          })}{" "}
          {olderVersion.removal ??
            t("web.library.client.versionInForce", {
              version: olderVersion.latest,
            })}{" "}
          <UiLink
            variant="prose"
            render={<Link href={entryHref} />}
            onClick={(event) => {
              followRouteLink(event, entryHref, leaveWithConfirm);
            }}
          >
            {t("web.library.client.viewCurrentVersion")}
          </UiLink>
        </Notice>
      )}
      {receipt?.removal ? (
        <EntryRemovalNotice message={receipt.title} tone={receipt.tone} />
      ) : (
        receipt && (
          <Notice role="status" tone={receipt.tone}>
            {receipt.title}
            {receipt.detail ? ` · ${receipt.detail}` : ""}
            {receipt.backHref &&
              receiptPathKey(receipt.backHref) !==
                receiptPathKey(currentUrlPath) &&
              receipt.backLabel && (
                <>
                  {" "}
                  <UiLink
                    variant="prose"
                    render={<Link href={receipt.backHref} />}
                    onClick={(event) => {
                      if (receipt.backHref) {
                        followRouteLink(
                          event,
                          receipt.backHref,
                          leaveWithConfirm,
                        );
                      }
                    }}
                  >
                    {receipt.backLabel}
                  </UiLink>
                </>
              )}
            {receipt.seeHref &&
              !reviewMode &&
              !(
                resolved.mode === "entry" &&
                !currentEntry?.proposed &&
                changeHref !== undefined
              ) && (
                <>
                  {" "}
                  <UiLink
                    variant="prose"
                    render={<Link href={receipt.seeHref} />}
                    onClick={(event) => {
                      if (receipt.seeHref) {
                        followRouteLink(
                          event,
                          receipt.seeHref,
                          leaveWithConfirm,
                        );
                      }
                    }}
                  >
                    {t("web.library.client.seeYourChange")}
                  </UiLink>
                </>
              )}
          </Notice>
        )
      )}
      {copiedMessage && (
        <Notice role="status" tone="success">
          {copiedMessage}
        </Notice>
      )}
      {manualCopy && (
        <ManualCopy
          value={manualCopy}
          label={t("web.library.client.linkLabel")}
        />
      )}
    </>
  ) : undefined;

  const mergedDecisions: Decisions = useMemo(
    () => ({ ...review?.decisions, ...localDecisions }),
    [review?.decisions, localDecisions],
  );
  const mergedProposals = mergeReviewProposals({
    review,
    revisedProposals,
    settledProposals,
    settledRoots,
    root: resolved.root,
    allEntries,
    takenBack,
    viewerName: viewer.name,
    localDecisions,
  });

  // Sticky: typing the text back must not drop the page.
  const keepDraft = editor !== undefined && (kept || unsaved || replaced);
  if (gone && keepDraft && !kept) setKept(true);
  if (kept && !editor) setKept(false);
  if (receipt?.refusal && !editor) setReceipt(undefined);
  if (leaving === "back" && !gone) setLeaving(undefined);
  const versionErasedGone = Boolean(gone && receipt?.versionErasedEntryId);
  useEffect(() => {
    if (!versionErasedGone || !receipt?.versionErasedEntryId) return;
    forgetRecentVisits(reader, scene.namespaceId, [
      receipt.versionErasedEntryId,
    ]);
    keepPendingReceipt({
      target: viewStateKey(
        reader,
        scene.namespaceId,
        scene.spaceId,
        null,
        receiptPathKey(knowledgeBase),
      ),
      value: {
        tone: "success",
        title: t("web.library.client.entryErased"),
        detail: receipt.detail,
        keeps: true,
      },
    });
    navigate(knowledgeBase);
  }, [
    versionErasedGone,
    receipt,
    reader,
    scene.namespaceId,
    scene.spaceId,
    knowledgeBase,
    navigate,
    t,
  ]);
  const keep =
    leaving !== undefined ||
    Boolean(receipt?.keeps) ||
    keepDraft ||
    sendingRemove ||
    sendingErase ||
    Boolean(eraseTarget) ||
    Boolean(eraseWrite) ||
    versionErasedGone ||
    Boolean(removalNotice);
  const reviewNavigation = closed
    ? {
        ...scene.navigation,
        permissions: new Set(
          [...(scene.navigation.permissions ?? [])].filter(
            (permission) => permission !== "write_content",
          ),
        ),
      }
    : scene.navigation;
  function buildReviewContext(proposal: ReviewProposal): ReviewContext {
    return {
      space: {
        name: spaceName,
        href: spaceHref(webBase, "space", {
          namespace: scene.namespace,
          space: scene.spaceSlug,
        }),
      },
      folderName: folderLabel(resolved.root, [proposal.folder], rootName),
      reviewer: { kind: "person", ...viewer },
      entries: availableEntries,
      baseHref: knowledgeBase,
      webBase,
      navigation: reviewNavigation,
      folders: knowledgeFolderOptions(resolved.root, format.compare),
      entryHref: (id) => entryUrlById.get(id),
      preview: (changing, decisions) =>
        previewLibrary(resolved.root, changing, decisions, settledBodies),
      ...(review?.ruleLimit ? { ruleLimit: review.ruleLimit } : {}),
    };
  }

  async function settleProposal(
    proposal: ReviewProposal,
    results: Decisions,
  ): Promise<GoalDecisionResult> {
    if (!canWrite) return undefined;
    const entries = Object.entries(results).filter(
      (entry): entry is [string, Decision] => entry[1] !== undefined,
    );
    for (const [changeId, decision] of entries) {
      const binding = review?.bindings[changeId];
      if (!binding) continue;
      const key = newIdempotencyKey();
      const common = {
        namespace: scene.namespaceId,
        space: scene.spaceId,
        proposal: binding.proposalUuid,
        hash: binding.hash,
        idempotencyKey: key,
      };
      const outcome = await decisionOutcomes.run(binding.requestId, key, () =>
        decision.kind === "approved"
          ? approveProposalAction(common)
          : binding.dismissal === "dismiss"
            ? dismissProposalAction({
                namespace: scene.namespaceId,
                space: scene.spaceId,
                proposal: binding.proposalUuid,
                idempotencyKey: key,
              })
            : declineProposalAction({
                ...common,
                reader,
                selectedId: decision.declineValue?.selectedId ?? null,
                text: decision.declineValue?.text,
              }),
      );
      if (!outcome) {
        router.refresh();
        return {
          kind:
            decisionOutcomes.status(binding.requestId) === "unverifiable"
              ? "unknown"
              : "refused",
          message:
            decisionOutcomes.message(binding.requestId) ??
            t("web.library.client.decisionFailed", { brand: t("brand") }),
        };
      }
      if (outcome !== "accepted" && !outcome.ok) {
        if (outcome.code === "knowledge.proposal_changed") {
          setRevisedProposals((previous) => new Set(previous).add(proposal.id));
        } else if (outcome.code === "request.already_withdrawn") {
          router.refresh();
        }
        return finishWriteFailure(
          outcome,
          t("web.library.client.decisionFailed", { brand: t("brand") }),
          true,
        );
      }
      attemptRef.current = undefined;
      if (outcome !== "accepted" && outcome.value.kind === "waiting") {
        router.refresh();
        return {
          kind: "pending",
          message: refusalText(t, {
            detail: outcome.value.detail,
            messageKey: outcome.value.messageKey,
          }),
        };
      }
      keepDecided(proposal, changeId, decision);
    }
    router.refresh();
    return undefined;
  }

  async function takeBack(
    proposal: ReviewProposal,
    changeId: string,
  ): Promise<GoalDecisionResult> {
    const binding = review?.bindings[changeId];
    if (!binding) return undefined;
    const result = await withdrawProposalAction({
      namespace: scene.namespaceId,
      space: scene.spaceId,
      request: binding.requestId,
      proposal: binding.proposalUuid,
      idempotencyKey: idempotencyKeyFor(`take-back|${binding.proposalUuid}`),
    });
    if (!result.ok) {
      return finishWriteFailure(
        result,
        t("web.library.client.takeBackFailed", { brand: t("brand") }),
        true,
      );
    }
    attemptRef.current = undefined;
    setSettledBodies((prev) => rememberBodies(resolved.root, new Map(prev)));
    setSettledProposals((prev) => ({ ...prev, [proposal.id]: proposal }));
    setSettledRoots((prev) => ({ ...prev, [proposal.id]: resolved.root }));
    setTakenBack((previous) => new Set(previous).add(changeId));
    router.refresh();
    return undefined;
  }

  const [reviewSelection, setReviewSelection] =
    useState<ReviewSelection | null>();
  const [focusedChangeId, setFocusedChangeId] = useState<string>();
  const [openCommentsUuid, setOpenCommentsUuid] = useState<string>();
  const [dismissedProposalComment, setDismissedProposalComment] =
    useState<string>();
  const addressedProposal = mergedProposals.find(
    ({ id }) => id === focusedRequestKey,
  );
  const focusedProposal = reviewMode ? undefined : addressedProposal;
  const activeProposal =
    reviewMode && reviewSelection !== undefined
      ? mergedProposals.find(({ id }) => id === reviewSelection?.proposalId)
      : addressedProposal;
  const uuidFor = (change: ReviewChange) =>
    change.erasure
      ? undefined
      : (change.proposalUuid ?? review?.bindings[change.id]?.proposalUuid);
  const linkedChange =
    linkedChangeUuid !== undefined
      ? addressedProposal?.changes.find(
          (change) => uuidFor(change)?.toLowerCase() === linkedChangeUuid,
        )
      : addressedProposal?.changes.length === 1
        ? addressedProposal.changes[0]
        : undefined;
  const activeChangeId =
    (reviewMode ? reviewSelection?.changeId : focusedChangeId) ??
    linkedChange?.id;
  const activeChange =
    activeProposal &&
    (activeProposal.changes.find(({ id }) => id === activeChangeId) ??
      activeProposal.changes[0]);
  const proposalUuid = activeChange && uuidFor(activeChange);
  const proposalCommentLink =
    linkedComment === dismissedProposalComment ? undefined : linkedComment;
  const linkTargetsActiveChange = Boolean(
    proposalCommentLink &&
    proposalUuid &&
    addressedProposal === activeProposal &&
    linkedChange?.id === activeChange.id,
  );
  const commentsReleased = isReleased("comments", scene.navigation.released);
  const commentScope = {
    webBase,
    namespaceId: scene.namespaceId,
    spaceId: scene.spaceId,
    space: { name: spaceName, role, closed },
    viewerId: viewerPersonId,
    readAt,
    timeZone,
    offline,
    canWriteContent:
      scene.navigation.permissions?.has("write_content") === true,
  };
  const entryKey =
    resolved.mode === "entry" ? resolved.key || resolved.entry.key || "" : "";
  const entryComments = useRecordComments({
    ...commentScope,
    enabled:
      commentsReleased &&
      !gone &&
      !editor &&
      !reviewMode &&
      !focusedProposal &&
      resolved.mode === "entry" &&
      !resolved.entry.removed &&
      !resolved.entry.proposed &&
      commentRecordTarget.safeParse({ recordKind: "entry", record: entryKey })
        .success,
    recordKind: "entry",
    recordRef: entryKey,
    recordId: viewStateKey(
      "entry",
      scene.namespaceId,
      scene.spaceId,
      currentEntry?.id,
    ),
    recordLabel: t("web.library.client.commentEntryLabel", {
      title: `\u2068${currentEntry?.name ?? ""}\u2069`,
    }),
    recordHref: entryHref ?? "",
    currentVersion:
      resolved.mode === "entry"
        ? (resolved.olderVersion?.viewing ?? resolved.version)
        : undefined,
  });
  const proposalComments = useRecordComments({
    ...commentScope,
    enabled:
      commentsReleased &&
      !gone &&
      Boolean(
        proposalUuid && !activeProposal.erasure && !activeProposal.erasedAt,
      ),
    load:
      (proposalUuid !== undefined && openCommentsUuid === proposalUuid) ||
      linkTargetsActiveChange,
    linkEnabled: linkTargetsActiveChange,
    recordKind: "proposal",
    recordRef: proposalUuid ?? "",
    recordId: viewStateKey(
      "proposal",
      scene.namespaceId,
      scene.spaceId,
      proposalUuid,
    ),
    recordLabel: t("web.library.client.commentProposalLabel", {
      title: `\u2068${activeChange?.title ?? ""}\u2069`,
    }),
    recordHref:
      activeProposal && proposalUuid
        ? `${knowledgeBase}?${new URLSearchParams({
            view: "review",
            request: activeProposal.id,
            change: proposalUuid,
          })}`
        : "",
  });
  const unavailableProposalLink = Boolean(
    commentsReleased &&
    !offline &&
    proposalCommentLink &&
    focusedRequestKey &&
    reviewSelection !== null &&
    (!linkedChange ||
      !uuidFor(linkedChange) ||
      addressedProposal?.erasure ||
      addressedProposal?.erasedAt ||
      proposalComments?.unavailableLink),
  );
  const onCommentsOpenChange = (open: boolean) => {
    setOpenCommentsUuid(open ? proposalUuid : undefined);
  };
  const dismissProposalComment = () => {
    setDismissedProposalComment(linkedComment);
  };
  const leaveProposalComments = (
    proposalId: string | undefined,
    changeId: string | undefined,
  ) => {
    if (
      linkTargetsActiveChange &&
      (proposalId !== activeProposal?.id || changeId !== activeChange?.id)
    )
      dismissProposalComment();
    setOpenCommentsUuid(undefined);
  };

  if (gone && !keep) notFound();
  const takeBackDialogId = takeBackDialog
    ? entryTakeBackDecisionId(takeBackDialog.entryId)
    : "";
  const notMeDialog = takeBackDialog && (
    <TakeBackDialog
      effects={takeBackDialog.effects}
      phone={phone}
      pending={
        takeBackDialog.pending || decisionOutcomes.locked(takeBackDialogId)
      }
      outcome={
        decisionOutcomes.outcome(
          entryTakeBackOutcomeId(takeBackDialog.entryId, takeBackDialog.target),
        ) ?? takeBackDialog.outcome
      }
      onConfirm={() => {
        void confirmNotMe();
      }}
      onClose={() => {
        setTakeBackDialog(undefined);
        focusNotMeTrigger();
      }}
    />
  );

  const reviewRequest = (proposal: ReviewProposal, change?: string) =>
    change
      ? review?.bindings[change]?.requestId
      : proposal.changes.flatMap(
          ({ id }) => review?.bindings[id]?.requestId ?? [],
        )[0];

  const reviewSlot = reviewMode && review && (
    <>
      <ReviewView
        {...scene}
        navigation={reviewNavigation}
        writesClosed={Boolean(closed)}
        webBase={webBase}
        proposals={mergedProposals}
        decisions={mergedDecisions}
        otherWaits={review.otherWaits}
        phone={phone}
        // The editor takes the review's place; closing it comes back to the change that was open.
        initial={reviewSelection?.proposalId ?? focusedRequestKey}
        initialChangeId={reviewSelection?.changeId ?? linkedChange?.id}
        onActiveChange={(selection) => {
          leaveProposalComments(selection?.proposalId, selection?.changeId);
          setReviewSelection(selection ?? null);
        }}
        onCommentsOpenChange={onCommentsOpenChange}
        onDismissCommentLink={dismissProposalComment}
        commentsFor={(proposal, change) =>
          proposal.id === activeProposal?.id && change.id === activeChange?.id
            ? proposalComments
            : undefined
        }
        opening={{ viewed: [] }}
        hiddenRules={review.hiddenRules}
        signal={(proposal) => {
          const request = review.waitingOnViewer[proposal.id];
          return (
            request && (
              <OpenedSignal namespace={scene.namespaceId} request={request} />
            )
          );
        }}
        onEditFirst={openProposalEditor}
        editOnApprove={false}
        approveAll={false}
        context={buildReviewContext}
        onEntry={(id) => {
          const href = entryUrlById.get(id);
          if (href) navigate(href);
        }}
        onBack={() => {
          navigate(knowledgeBase);
        }}
        onSettle={settleProposal}
        decisionStatus={(proposal, change) =>
          decisionOutcomes.outcome(reviewRequest(proposal, change))
        }
        decisionLocked={(proposal, change) =>
          decisionOutcomes.locked(reviewRequest(proposal, change) ?? "")
        }
        onTakeBack={canWrite ? takeBack : undefined}
        onNotMe={proposalNotMe.control}
        proposalActions={hasEraseAuthority ? proposalEraseAction : undefined}
        renderChangeAction={hasEraseAuthority ? changeEraseAction : undefined}
      />
    </>
  );

  const focusedWaiting =
    review?.focusedKey && review.waitingOnViewer[review.focusedKey];

  const focusRequest = focusedProposal && reviewRequest(focusedProposal);
  const focusDecisionOutcome = decisionOutcomes.outcome(focusRequest);
  const focusNode = focusedProposal && (
    <FocusedReview
      key={focusedProposal.id}
      writesClosed={Boolean(closed && !focusedProposal.erasure)}
      proposal={
        closed &&
        !focusedProposal.erasure &&
        focusedProposal.condition !== "decided"
          ? { ...focusedProposal, condition: "viewer" }
          : focusedProposal
      }
      decisions={mergedDecisions}
      initialChangeId={linkedChange?.id}
      onActiveChange={(change) => {
        leaveProposalComments(focusedProposal.id, change);
        setFocusedChangeId(change);
      }}
      commentsFor={(change) =>
        change.id === activeChange?.id ? proposalComments : undefined
      }
      onCommentsOpenChange={onCommentsOpenChange}
      onDismissCommentLink={dismissProposalComment}
      opening={{ viewed: [] }}
      context={buildReviewContext(focusedProposal)}
      phone={phone}
      focusOnOpen
      onEditFirst={openProposalEditor}
      editOnApprove={false}
      approveAll={false}
      outcome={focusDecisionOutcome ?? (phone ? focusOutcome : undefined)}
      formOutcome={focusDecisionOutcome ?? focusOutcome}
      decisionsSuspended={decisionOutcomes.locked(focusRequest ?? "")}
      backHref={currentUrlPath}
      onBack={() => {
        navigate(currentUrlPath);
      }}
      onEntry={(id) => {
        const href = entryUrlById.get(id);
        if (href) navigate(href);
      }}
      onDecision={(id, decision) => {
        const marker = `${id}|${
          focusedProposal.changes.find((change) => change.id === id)
            ?.revision ?? ""
        }`;
        if (decidingRef.current.has(marker)) return;
        decidingRef.current.add(marker);
        void settleProposal(focusedProposal, { [id]: decision })
          .then(setFocusOutcome, (error: unknown) => {
            const answer = thrownWrite(error);
            setFocusOutcome(
              "messageKey" in answer
                ? {
                    kind: answer.kind,
                    message: refusalText(t, answer) ?? answer.message,
                  }
                : answer,
            );
          })
          .finally(() => {
            decidingRef.current.delete(marker);
          });
      }}
      onApproveAll={() => {}}
      onNotMe={proposalNotMe.control}
      completedAction={
        hasEraseAuthority ? proposalEraseAction(focusedProposal) : undefined
      }
      renderChangeAction={
        hasEraseAuthority && focusedProposal.changes.length > 1
          ? changeEraseAction
          : undefined
      }
      onTakeBack={
        canWrite
          ? async (proposal, changeId) => {
              setFocusOutcome(undefined);
              const outcome = await takeBack(proposal, changeId);
              if (outcome?.kind !== "refused") return outcome;
              setFocusOutcome(outcome);
              return undefined;
            }
          : undefined
      }
    />
  );

  const goneView =
    gone &&
    (sendingRemove ||
      sendingErase ||
      Boolean(eraseTarget) ||
      eraseWrite === "unknown" ||
      versionErasedGone ||
      removalNotice ||
      receipt?.removal);
  function handleDeleteDraft() {
    if (editor && !editor.proposal) {
      clearDraftFor(editor.creating, editor.recordId);
    }
    void leaveBackStep().then(() => {
      releaseLeaveGuard();
      setAttachmentUpload(undefined);
      setEditor(undefined);
    });
  }

  const goneMessage =
    removalNotice ?? (receipt?.removal ? receipt.title : undefined);

  return (
    <>
      {goneView || unavailableProposalLink ? (
        <>
          {goneMessage && (
            <EntryRemovalNotice message={goneMessage} tone={receipt?.tone} />
          )}
          <AddressStateView
            state="unknown"
            phone={phone}
            backHref={knowledgeBase}
            onNavigate={navigate}
          />
        </>
      ) : (
        <>
          {currentEntry && (
            <Opening
              namespace={scene.namespaceId}
              space={scene.spaceId}
              object={{ kind: "knowledge", id: currentEntry.id }}
              request={review?.focusedRequestId}
            />
          )}
          {currentEntry?.removed && <ForgetRecentVisit id={currentEntry.id} />}
          {review?.focusedRequestId ? (
            <RecentVisit
              kind="request"
              id={review.focusedRequestId}
              spaceId={scene.spaceId}
            />
          ) : (
            currentEntry &&
            !currentEntry.removed && (
              <RecentVisit
                kind="knowledge"
                id={currentEntry.id}
                spaceId={scene.spaceId}
                folder={(currentEntry.canonicalPath ?? resolved.path).join("/")}
              />
            )
          )}
          {focusedWaiting && (
            <OpenedSignal
              namespace={scene.namespaceId}
              request={focusedWaiting}
            />
          )}
          <KnowledgeView
            {...scene}
            webBase={webBase}
            spaceName={spaceName}
            root={resolved.root}
            edge={closed ? "readonly" : undefined}
            focusStore={focusStore}
            personalContext={
              personalContext && contextSource
                ? { ...personalContext, source: contextSource }
                : undefined
            }
            location={{
              path: resolved.path,
              entryId: currentEntry?.id,
              order,
            }}
            query={query}
            search={search}
            phone={phone}
            canReview={canWrite && Boolean(review)}
            review={reviewSlot || undefined}
            entryComments={
              entryComments && currentEntry
                ? { entryId: currentEntry.id, record: entryComments }
                : undefined
            }
            waiting={resolved.mode === "entry" ? undefined : review?.waiting}
            waitingActor={waitingChanges?.actor}
            own={canWrite ? review?.own : undefined}
            changeLink={changeLink}
            onResumeDraft={
              canEditHere &&
              resolved.mode === "entry" &&
              !resolved.entry.removed &&
              !resolved.entry.proposed &&
              savedEntryDraft &&
              !draftGoneFromEntry(resolved, savedEntryDraft) &&
              (!savedDraftOpeningKey || readerDraftCheckStatus === "ready") &&
              !editor
                ? openEditEditor
                : undefined
            }
            attachmentError={
              attachmentOffline
                ? t("web.library.client.attachmentOffline")
                : undefined
            }
            versionCount={
              resolved.mode === "entry" ? resolved.version : undefined
            }
            canEdit={canEditHere}
            canFix={
              canEditHere &&
              (currentEntry?.flag === "broken-links" ||
                Boolean(
                  currentEntry?.flags?.some(
                    ({ flag }) => flag === "broken_link",
                  ),
                ))
            }
            pin={canShowEntryPin ? recordPin.controls : undefined}
            canSeeProposed={
              resolved.mode === "entry" && Boolean(resolved.entry.proposed)
            }
            entryActions={(() => {
              if (!currentEntry || currentEntry.proposed || gone) {
                return undefined;
              }
              const items: { id: string; label: string; disabled?: boolean }[] =
                [];
              if (canEditHere && !notKeptVersion && !currentEntry.removed) {
                const hasBroken =
                  currentEntry.flag === "broken-links" ||
                  Boolean(
                    currentEntry.flags?.some(
                      ({ flag }) => flag === "broken_link",
                    ),
                  );
                const hasReviewDue =
                  currentEntry.flag === "review-due" ||
                  Boolean(
                    currentEntry.flags?.some(
                      ({ flag }) => flag === "review_date_passed",
                    ),
                  );
                if (
                  currentEntry.canMark === true &&
                  (hasBroken || !hasReviewDue)
                ) {
                  items.push({
                    id: "/mark-up-to-date",
                    label: t("web.library.reading.markUpToDate"),
                    disabled: markPending,
                  });
                }
                if (!contributor) {
                  items.push({
                    id: "/review-date",
                    label: t("web.library.reading.setReviewDate"),
                  });
                }
                if (canRemoveHere) {
                  items.push({
                    id: "/remove",
                    label: t("web.library.client.removeEntry"),
                  });
                }
              }
              if (hasEraseAuthority) {
                items.push({
                  id: "/erase",
                  label: t("web.library.client.eraseForGood"),
                });
              }
              return items.length ? items : undefined;
            })()}
            role={role}
            liveEntry={!olderVersion && !notKeptVersion && !gone}
            markPending={markPending}
            onMarkUpToDate={(entry) => {
              void handleMarkUpToDate(entry);
            }}
            onReviewDate={(entry) => {
              openReviewDateDialog(entry);
            }}
            notMeDisabled={entryTakeBackLocked}
            onNotMeMark={(entry, mark) => {
              const entryPath = [
                ...(entry.canonicalPath ?? []),
                entry.slug ?? entry.id,
              ].join("/");
              void startNotMe(entry.id, { kind: "mark", mark }, entryPath).then(
                (failure) => {
                  if (failure) setReceipt({ tone: "warning", title: failure });
                },
              );
            }}
            activity={false}
            healthSummary={healthSummary}
            onHealth={() => {
              const href = knowledgeAddress({ ...scene, webBase }, "health");
              if (href) navigate(href);
            }}
            empty={isEmpty && !editor}
            onConnectTool={
              agents
                ? () => {
                    router.push(
                      connectToolAddress(
                        agents,
                        scene.namespace,
                        scene.spaceId,
                      ),
                    );
                  }
                : undefined
            }
            ruleUse={0}
            spacePageLayout
            spaceBanner={spaceBanner}
            creatingEntry={editor?.creating && !editor.proposal}
            entryEditorName={editor?.proposal ? editor.base.name : undefined}
            entryEditor={
              editor ? (
                <EntryEditorPage
                  key={editor.sessionId}
                  {...scene}
                  webBase={webBase}
                  phone={phone}
                  formId={formId}
                  draftSaved={draftSaved}
                  attachmentUpload={attachmentUpload}
                  onAttachmentChange={() => {
                    attemptRef.current = undefined;
                    setAttachmentUpload(undefined);
                  }}
                  onRetryAttachment={() => {
                    const current = latestEditorRef.current;
                    if (
                      !current ||
                      publishingRef.current ||
                      current.pendingConflict ||
                      blocked
                    ) {
                      return;
                    }
                    publishingRef.current = true;
                    const received =
                      attemptRef.current?.uploaded?.received ?? 0;
                    setAttachmentUpload({ phase: "sending", received });
                    void runPublish(current)
                      .then((outcome) => {
                        if (!outcome) {
                          setAttachmentUpload((previous) =>
                            previous?.phase === "sending"
                              ? { phase: "chosen", received: 0 }
                              : previous,
                          );
                          return;
                        }
                        if (outcome.kind === "unknown") {
                          setAttachmentUpload({
                            phase: "failed",
                            received:
                              attemptRef.current?.uploaded?.received ??
                              received,
                            code: "report.unknown",
                          });
                        } else if (outcome.kind === "refused") {
                          setAttachmentUpload({
                            phase: "chosen",
                            received: 0,
                          });
                          setReceipt({
                            tone: "warning",
                            title: outcome.message,
                            refusal: true,
                          });
                        }
                      })
                      .catch(() => {
                        setAttachmentUpload((previous) =>
                          previous
                            ? {
                                ...previous,
                                phase: "failed",
                                code: isBrowserOffline()
                                  ? "network"
                                  : "report.unknown",
                              }
                            : undefined,
                        );
                      })
                      .finally(() => {
                        publishingRef.current = false;
                      });
                  }}
                  hasSavedDraft={
                    isPersistedDraftKind &&
                    (editor.creating
                      ? savedNewDraft !== undefined
                      : savedEntryDraft !== undefined)
                  }
                  onDeleteDraft={
                    isPersistedDraftKind ? handleDeleteDraft : undefined
                  }
                  waitingBand={
                    !editor.creating &&
                    !editor.proposal &&
                    waitingChanges?.link &&
                    changeHref ? (
                      <EditorWaitingBand
                        hue={
                          levelsAt(
                            resolved.root,
                            editor.draft.folderPath ?? resolved.path,
                          ).at(-1)?.hue ?? "rules"
                        }
                        phone={phone}
                        actor={waitingChanges.actor}
                        count={waitingChanges.count}
                        label={t("web.library.client.review")}
                        onReview={() => {
                          leaveWithConfirm(changeHref);
                        }}
                      />
                    ) : undefined
                  }
                  hue={
                    levelsAt(
                      resolved.root,
                      editor.draft.folderPath ?? resolved.path,
                    ).at(-1)?.hue
                  }
                  spaceName={spaceName}
                  namesFolder={editor.namesFolder}
                  skipDuplicateCheck={
                    unansweredMarker !== undefined &&
                    unansweredMarker === currentPublishMarker
                  }
                  // The phone editor covers the page's own banners.
                  spaceBanner={
                    phone ? (
                      <>
                        {offlineRetry && (
                          <OfflineNotice onRetry={offlineRetry} />
                        )}
                        {spaceBanner}
                      </>
                    ) : undefined
                  }
                  base={editor.base}
                  draft={editor.draft}
                  // A stale tree holds this entry at its old folder, taking that path.
                  entries={availableEntries.filter(
                    ({ id, proposed }) =>
                      id !== editor.recordId &&
                      id !== editor.replacedRemoved?.id &&
                      // A proposed new entry would count as its own duplicate.
                      !(editor.proposal && proposed),
                  )}
                  folders={editorFolders(folderOptions, editor)}
                  creating={editor.creating}
                  contributor={contributor && !editor.proposal}
                  allowUnchanged={editor.proposal?.edited}
                  focusTitle={Boolean(editor.proposal)}
                  blocked={blocked}
                  canAttach={
                    // Approving an edited proposal sends text only.
                    !editor.proposal &&
                    isReleased("web_uploads", scene.navigation.released) &&
                    isReleased("uploads", scene.navigation.released)
                  }
                  canSetReviewDate={false}
                  canMarkRule={false}
                  impact={impact}
                  today={today}
                  conflict={
                    revisedRead
                      ? {
                          latest: revisedRead,
                          date: proposedChange.revisedAt
                            ? format.monthDay(proposedChange.revisedAt)
                            : "",
                          heading: t("web.library.confirm.proposalChanged"),
                          unchanged: t("web.library.confirm.proposalUnchanged"),
                        }
                      : conflict && {
                          latest: latestParts(conflict),
                          who: conflict.who,
                          date: conflict.date,
                        }
                  }
                  onResolveConflict={(keep) => {
                    const current = latestEditorRef.current;
                    if (!current) return;
                    if (current.proposal && revised && revisedRead) {
                      setEditor({
                        ...current,
                        ...rebaseDraft(
                          current.draft,
                          current.base,
                          revisedRead,
                          keep,
                        ),
                        version: revised.version,
                        proposal: revised.proposal,
                        beforeUsingLatest: keep
                          ? undefined
                          : {
                              base: current.base,
                              draft: current.draft,
                              version: current.version,
                              proposal: current.proposal,
                            },
                      });
                      return;
                    }
                    if (!current.pendingConflict) return;
                    const { version, conflict } = current.pendingConflict;
                    const nextSession: EditorSession = {
                      ...current,
                      ...rebaseDraft(
                        current.draft,
                        current.base,
                        latestParts(conflict),
                        keep,
                      ),
                      version,
                      pendingConflict: undefined,
                      beforeUsingLatest: keep
                        ? undefined
                        : {
                            base: current.base,
                            draft: current.draft,
                            version: current.version,
                            pendingConflict: { version, conflict },
                          },
                    };
                    setEditor(nextSession);
                    syncDraftFor(nextSession);
                  }}
                  onUndoUseLatest={
                    editor.beforeUsingLatest &&
                    (() => {
                      const current = latestEditorRef.current;
                      if (!current?.beforeUsingLatest) return;
                      const nextSession: EditorSession = {
                        ...current,
                        ...current.beforeUsingLatest,
                        beforeUsingLatest: undefined,
                      };
                      setEditor(nextSession);
                      syncDraftFor(nextSession);
                    })
                  }
                  mergedBy={
                    savedConflict?.merged === undefined
                      ? undefined
                      : (savedConflict.conflict.who ?? "")
                  }
                  removed={removedEntry}
                  onKeepAsNew={() => {
                    const existingNew = readKeptDraft(
                      keptOwner,
                      newDraftKey,
                      "draft",
                    ) as KeptEntryDraft | undefined;
                    if (existingNew) {
                      setSavedNewDraft(existingNew);
                      setDialog("replace-new-draft");
                      return;
                    }
                    applyKeepAsNew();
                  }}
                  onUpdate={(draft) => {
                    const current = latestEditorRef.current;
                    if (!current) return;
                    const nextSession: EditorSession = {
                      ...current,
                      draft,
                      beforeUsingLatest: undefined,
                    };
                    latestEditorRef.current = nextSession;
                    setEditor(nextSession);
                    syncDraftFor(nextSession);
                  }}
                  folderOf={(id) => folderByEntryId.get(id) ?? rootName}
                  entryHref={(id) => entryUrlById.get(id)}
                  entryLinks={entryLinks}
                  actions={
                    <EntryEditorActions
                      phone={phone}
                      formId={formId}
                      spaceName={spaceName}
                      base={editor.base}
                      draft={editor.draft}
                      contributor={contributor && !editor.proposal}
                      restriction={blocked ?? impact.restriction}
                      submitLabel={
                        editor.proposal
                          ? t("web.library.confirm.reviewEdits")
                          : undefined
                      }
                      allowUnchanged={editor.proposal?.edited}
                      conflict={Boolean(conflict || revisedRead)}
                      removed={Boolean(removedEntry)}
                      busy={attachmentUpload?.phase === "sending"}
                      onClose={closeEditor}
                    />
                  }
                  overlay={phone ? confirmationPresence : undefined}
                  onBack={() => {
                    closeEditor(hasDraftChanges(editor.draft, editor.base));
                  }}
                  onDialog={(nextDialog) => {
                    if (publishingRef.current) return;
                    if (nextDialog === "publish" && blocked) return;
                    if (
                      nextDialog === "discard" &&
                      !hasDraftChanges(editor.draft, editor.base)
                    ) {
                      void leaveBackStep().then(() => {
                        releaseLeaveGuard();
                        setEditor(undefined);
                      });
                      return;
                    }
                    if (nextDialog === "publish") {
                      setPublishOutcome(undefined);
                      setPublishProposalKey(undefined);
                    }
                    setDialog(nextDialog);
                  }}
                />
              ) : undefined
            }
            entryHistory={
              resolved.mode === "history" && entryHref ? (
                <EntryHistory
                  {...scene}
                  webBase={webBase}
                  hue={
                    levelsAt(resolved.root, resolved.path).at(-1)?.hue ??
                    "rules"
                  }
                  initialStep={resolved.hasVersionQuery ? "detail" : undefined}
                  entry={resolved.entry}
                  versions={resolved.versions}
                  currentVersion={resolved.currentVersion}
                  selected={resolved.selected}
                  phone={phone}
                  canRestore={canWrite}
                  asProposal={contributor}
                  canErase={hasEraseAuthority}
                  eraseDisabled={false}
                  canVoid={(version) => Boolean(version.mayTakeBack)}
                  notMeDisabled={entryTakeBackLocked}
                  disabled={!canWrite}
                  entryLinks={entryLinks}
                  onSelect={(version) => {
                    const base = `${entryHref}/history`;
                    navigate(
                      !phone && version === resolved.currentVersion
                        ? base
                        : `${base}?r=${String(version)}`,
                    );
                  }}
                  onBack={() => {
                    navigate(entryHref);
                  }}
                  onDialog={handleHistoryDialog}
                />
              ) : undefined
            }
            onLocation={handleLocation}
            onQuery={handleQuery}
            onAction={handleAction}
            onReview={openReview}
            onFix={() => {
              handleAction("/edit");
            }}
          />
          {focusNode &&
            !editor?.proposal &&
            (phone ? (
              focusNode
            ) : (
              <Drawer
                side="end"
                open
                onOpenChange={(open) => {
                  if (!open) navigate(currentUrlPath);
                }}
              >
                <DrawerBackdrop />
                <DrawerContent
                  className={css.focusDrawer}
                  initialFocus="[data-review-heading]"
                >
                  <header className={css.focusHeader}>
                    <DrawerTitle>{t("web.library.client.review")}</DrawerTitle>
                    <IconButton
                      icon={X}
                      label={t("web.library.client.close")}
                      onClick={() => {
                        navigate(currentUrlPath);
                      }}
                    />
                  </header>
                  <div className={css.focusBody}>
                    <div className={css.focusNotes}>
                      {receipt?.forProposal && (
                        <Notice role="status" tone={receipt.tone}>
                          {receipt.title}
                          {receipt.detail ? ` · ${receipt.detail}` : ""}
                        </Notice>
                      )}
                      {!focusDecisionOutcome && (
                        <OutcomeLine outcome={focusOutcome} />
                      )}
                    </div>
                    {focusNode}
                  </div>
                </DrawerContent>
              </Drawer>
            ))}
        </>
      )}
      {!(phone && editor) && confirmationPresence}
      {!goneView && reviewDateDialog && (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open && !reviewDateDialog.pending)
              setReviewDateDialog(undefined);
          }}
        >
          <DialogContent>
            <DialogTitle>
              {t("web.library.reading.reviewDateTitle")}
            </DialogTitle>
            <DialogDescription>
              {t("web.library.reading.reviewDateDescription")}
            </DialogDescription>
            <DatePicker
              mode="review"
              value={
                reviewDateDialog.value &&
                /^\d{4}-\d{2}-\d{2}$/u.test(reviewDateDialog.value)
                  ? reviewDateDialog.value
                  : null
              }
              presentation={phone ? "sheet" : "auto"}
              disabled={reviewDateDialog.pending}
              labels={{
                title: t("web.library.reading.reviewDateTitle"),
                empty: t("web.library.reading.noReviewDate"),
                clear: t("web.library.reading.clearReviewDate"),
                input: t("web.library.reading.reviewDateInput"),
              }}
              triggerLabel={(value) =>
                value
                  ? displayCalendarDate(locale, value, true)
                  : t("web.library.reading.noReviewDate")
              }
              onValueChange={(next) => {
                setReviewDateDialog((state) =>
                  state ? { ...state, value: next, outcome: undefined } : state,
                );
              }}
            />
            <OutcomeLine outcome={reviewDateDialog.outcome} />
            <DialogFooter>
              <Button
                variant="secondary"
                disabled={reviewDateDialog.pending}
                onClick={() => {
                  setReviewDateDialog(undefined);
                }}
              >
                {t("web.library.reading.cancelReviewDate")}
              </Button>
              <Button
                variant="primary"
                loading={reviewDateDialog.pending}
                onClick={() => {
                  void saveReviewDate();
                }}
              >
                {t("web.library.reading.saveReviewDate")}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      )}
      {!goneView && notMeDialog}
      {!goneView && proposalNotMe.dialog}
      {!goneView && recordPin.toaster}
    </>
  );
}

function mergeReviewProposals({
  review,
  revisedProposals,
  settledProposals,
  settledRoots,
  root,
  allEntries,
  takenBack,
  viewerName,
  localDecisions,
}: {
  review: KnowledgeReviewData | undefined;
  revisedProposals: ReadonlySet<string>;
  settledProposals: Readonly<Record<string, ReviewProposal>>;
  settledRoots: Readonly<Record<string, Folder>>;
  root: Folder;
  allEntries: readonly { id: string; name: string }[];
  takenBack: ReadonlySet<string>;
  viewerName: string;
  localDecisions: Readonly<Record<string, Decision>>;
}): ReviewProposal[] {
  if (!review) return [];
  const live = new Set(review.proposals.map((p) => p.id));
  const entryNameById = new Map(allEntries.map((item) => [item.id, item.name]));
  return [
    ...review.proposals.map((p) =>
      revisedProposals.has(p.id) && !p.condition
        ? { ...p, condition: "revised" as const }
        : p,
    ),
    ...Object.values(settledProposals).filter((p) => !live.has(p.id)),
  ].map((p) => {
    const settledLocally = !live.has(p.id);
    const changes = p.changes.map((change) => {
      const updated =
        !p.withdrawal && localDecisions[change.id]
          ? { ...change, takenBackBy: undefined }
          : change;
      const localSettlement =
        settledLocally ||
        Boolean(localDecisions[updated.id]) ||
        takenBack.has(updated.id);
      const canEraseSettled =
        !updated.erasure &&
        !p.erasure &&
        !p.erasedAt &&
        (localSettlement || Boolean(updated.withdrawn));
      if (!canEraseSettled) return updated;
      if (!localSettlement || updated.kind === "new") {
        return { ...updated, erasable: true };
      }
      const refreshed = settledRoots[p.id] !== root;
      const approvedName =
        localDecisions[updated.id]?.kind === "approved"
          ? updated.name
          : undefined;
      const eraseTargetName =
        !refreshed && approvedName
          ? approvedName
          : (entryNameById.get(updated.entryId) ??
            (settledLocally
              ? (approvedName ?? updated.eraseTargetName)
              : updated.eraseTargetName));
      return { ...updated, erasable: true, eraseTargetName };
    });
    return withTakenBack({ ...p, changes }, takenBack, viewerName);
  });
}

/** `proposal` with the changes taken back on this page, ahead of the refreshed read. */
function withTakenBack(
  proposal: ReviewProposal,
  takenBack: ReadonlySet<string>,
  by: string,
): ReviewProposal {
  if (!proposal.changes.some(({ id }) => takenBack.has(id))) return proposal;
  const withdrawal = { by, requestKey: proposal.id };
  const changes = proposal.changes.map((change) =>
    takenBack.has(change.id)
      ? { ...change, withdrawn: change.withdrawn ?? withdrawal }
      : change,
  );
  return changes.every(({ withdrawn }) => withdrawn)
    ? {
        ...proposal,
        changes,
        condition: "decided",
        withdrawal: proposal.withdrawal ?? withdrawal,
      }
    : { ...proposal, changes };
}

function rememberBodies(folder: Folder, bodies: Map<string, string>) {
  for (const entry of folder.entries) {
    if (entry.body) bodies.set(entry.id, entry.body);
  }
  for (const child of folder.folders) rememberBodies(child, bodies);
  return bodies;
}
