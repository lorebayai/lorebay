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
import type {
  KnowledgeReviewData,
  readWayToChange,
} from "../../server/knowledge-review";
import {
  isBrowserOffline,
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
import { hasCommentEditDraft } from "../../views/spaces/comments/comment-drafts";
import {
  deleteKnowledgeDraftIfMatch,
  matchesSavedDraft,
  readKnowledgeDraft,
  rehydrateDraft,
  saveKnowledgeDraftIfUnchanged,
  useKnowledgeDraft,
  type StoredEntryDraft,
} from "../../views/spaces/knowledge/editor/entry-draft-store";
import {
  approveProposalAction,
  checkDraftBaseAction,
  declineProposalAction,
  dismissProposalAction,
  eraseEntryAction,
  eraseProposalAction,
  eraseVersionAction,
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

const emptyDraft: Draft = {
  folder: "",
  name: "",
  summary: "",
  body: "",
  rule: false,
};

type EditorSession = {
  sessionId?: number;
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
  /** Entry ID whose non-last version was just erased (handles concurrent last-version erase). */
  versionErasedEntryId?: string;
  /** Goes when the editor closes or the next publish is answered. */
  refusal?: boolean;
};

// Module state outlives navigation and sign-out, and paths can be reused.
let pendingReceipt: { target: string; value: BannerReceipt } | undefined;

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
  const [eraseTarget, setEraseTarget] = useState<EraseTarget | undefined>(
    undefined,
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
      pendingReceipt = undefined;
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
  const editorSessionSeqRef = useRef(0);
  const draftRevisionRef = useRef<{
    sessionId: number;
    revision: string | null;
  }>({ sessionId: 0, revision: null });
  const erasedCheckRef = useRef<Set<string>>(new Set());
  const [otherTabDraft, setOtherTabDraft] = useState<{
    sessionId: number;
    entryId: string;
    current: StoredEntryDraft;
  }>();
  const isPersistedDraftKind = editor !== undefined && !editor.proposal;
  const savedEntryDraft = useKnowledgeDraft(
    viewerPersonId,
    scene.namespaceId,
    scene.spaceId,
    currentEntry?.id,
  );
  const activeSavedDraft = useKnowledgeDraft(
    viewerPersonId,
    scene.namespaceId,
    scene.spaceId,
    isPersistedDraftKind ? editor.recordId : undefined,
  );
  const draftDirty =
    editor !== undefined && hasDraftChanges(editor.draft, editor.base);
  const activeOtherTabDraft =
    editor &&
    otherTabDraft &&
    otherTabDraft.sessionId === (editor.sessionId ?? 0) &&
    otherTabDraft.entryId === editor.recordId
      ? otherTabDraft.current
      : undefined;
  const draftSaved =
    isPersistedDraftKind &&
    draftDirty &&
    !activeOtherTabDraft &&
    matchesSavedDraft(
      activeSavedDraft,
      editor.draft,
      editor.base,
      editor.version,
    );
  useEffect(() => {
    if (
      editor ||
      !currentEntry ||
      !savedEntryDraft ||
      resolved.mode !== "entry"
    )
      return;
    const liveVersion = resolved.version ?? 1;
    if (savedEntryDraft.baseVersion === liveVersion) return;
    const checkKey = `${currentEntry.id}:${String(savedEntryDraft.baseVersion)}`;
    if (erasedCheckRef.current.has(checkKey)) return;
    erasedCheckRef.current.add(checkKey);
    void checkDraftBaseAction({
      namespace: scene.namespace,
      space: scene.spaceSlug,
      entry: currentEntry.id,
      version: savedEntryDraft.baseVersion,
    }).then((answer) => {
      if (answer.status === "erased") {
        const deleted = deleteKnowledgeDraftIfMatch(
          viewerPersonId,
          scene.namespaceId,
          scene.spaceId,
          currentEntry.id,
          (stored) => stored.baseVersion === savedEntryDraft.baseVersion,
        );
        if (deleted) {
          setReceipt({
            tone: "info",
            title: t("web.library.editor.draftBaseErased"),
          });
        }
      } else if (answer.status === "unknown") {
        erasedCheckRef.current.delete(checkKey);
      }
    });
  }, [
    currentEntry,
    editor,
    resolved,
    savedEntryDraft,
    scene.namespace,
    scene.namespaceId,
    scene.spaceSlug,
    scene.spaceId,
    t,
    viewerPersonId,
  ]);
  useEffect(() => {
    if (!isPersistedDraftKind) return;
    const sessionId = editor.sessionId ?? 0;
    const tracked = draftRevisionRef.current;
    const expectedRevision =
      tracked.sessionId === sessionId ? tracked.revision : null;
    if (!draftDirty) {
      if (expectedRevision !== null) {
        const deleted = deleteKnowledgeDraftIfMatch(
          viewerPersonId,
          scene.namespaceId,
          scene.spaceId,
          editor.recordId,
          expectedRevision,
        );
        if (deleted) {
          draftRevisionRef.current = { sessionId, revision: null };
        }
      }
      return;
    }
    if (editor.draft.attachmentFile !== undefined) return;
    if (activeOtherTabDraft) return;
    const existing = readKnowledgeDraft(
      viewerPersonId,
      scene.namespaceId,
      scene.spaceId,
      editor.recordId,
    );
    if (
      matchesSavedDraft(existing, editor.draft, editor.base, editor.version)
    ) {
      draftRevisionRef.current = {
        sessionId,
        revision: existing?.revision ?? expectedRevision,
      };
      return;
    }
    const result = saveKnowledgeDraftIfUnchanged(
      viewerPersonId,
      scene.namespaceId,
      scene.spaceId,
      editor.recordId,
      {
        draft: editor.draft,
        base: editor.base,
        baseVersion: editor.version,
      },
      expectedRevision,
    );
    if (result.ok) {
      draftRevisionRef.current = { sessionId, revision: result.entry.revision };
    } else if (result.reason === "conflict") {
      setOtherTabDraft({
        sessionId,
        entryId: editor.recordId,
        current: result.current,
      });
    }
  }, [
    activeOtherTabDraft,
    isPersistedDraftKind,
    editor,
    draftDirty,
    viewerPersonId,
    scene.namespaceId,
    scene.spaceId,
  ]);
  const unsaved =
    draftDirty &&
    (Boolean(editor.proposal) ||
      editor.draft.attachmentFile !== undefined ||
      !draftSaved);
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
    const stored = namesFolder
      ? undefined
      : readKnowledgeDraft(
          viewerPersonId,
          scene.namespaceId,
          scene.spaceId,
          "new",
        );
    editorSessionSeqRef.current += 1;
    const sessionId = editorSessionSeqRef.current;
    draftRevisionRef.current = {
      sessionId,
      revision: stored?.revision ?? null,
    };
    setOtherTabDraft(undefined);
    setDialog(undefined);
    setEditor({
      sessionId,
      creating: true,
      namesFolder,
      recordId: "new",
      version: 1,
      base: stored ? rehydrateDraft(stored.base, {}) : base,
      draft: stored ? rehydrateDraft(stored.draft, {}) : base,
    });
  }

  function applyOpenedEntryEditor(
    entry: Extract<typeof resolved, { mode: "entry" }>,
    stored: StoredEntryDraft | undefined,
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
    const rehydrated = stored
      ? {
          base: rehydrateDraft(stored.base, {
            path: livePath,
            attachments: entry.entry.attachments,
          }),
          draft: rehydrateDraft(stored.draft, {
            path: livePath,
            attachments: entry.entry.attachments,
          }),
          version: stored.baseVersion,
        }
      : {
          base: liveBase,
          draft: liveBase,
          version: entry.version ?? 1,
        };
    editorSessionSeqRef.current += 1;
    const sessionId = editorSessionSeqRef.current;
    draftRevisionRef.current = {
      sessionId,
      revision: stored?.revision ?? null,
    };
    setOtherTabDraft(undefined);
    setDialog(undefined);
    // Keep stored.baseVersion without synthesizing a local conflict so submission runs server merge first.
    setEditor({
      sessionId,
      creating: false,
      recordId: entry.entry.id,
      recordKey: entry.key,
      version: rehydrated.version,
      base: rehydrated.base,
      draft: rehydrated.draft,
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
    const entry = resolved;
    const liveVersion = entry.version ?? 1;
    const stored = readKnowledgeDraft(
      viewerPersonId,
      scene.namespaceId,
      scene.spaceId,
      entry.entry.id,
    );
    if (stored && stored.baseVersion !== liveVersion) {
      void checkDraftBaseAction({
        namespace: scene.namespace,
        space: scene.spaceSlug,
        entry: entry.entry.id,
        version: stored.baseVersion,
      }).then((answer) => {
        if (answer.status === "erased") {
          deleteKnowledgeDraftIfMatch(
            viewerPersonId,
            scene.namespaceId,
            scene.spaceId,
            entry.entry.id,
            (item) => item.baseVersion === stored.baseVersion,
          );
          setReceipt({
            tone: "info",
            title: t("web.library.editor.draftBaseErased"),
          });
          applyOpenedEntryEditor(entry, undefined);
          return;
        }
        applyOpenedEntryEditor(entry, stored);
      });
      return;
    }
    applyOpenedEntryEditor(entry, stored);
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
    const stepUp = byAddress ? session.proposal?.stepUpHref : undefined;
    setEditor({ ...session, cancelHref: signInHref(stepUp) });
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
  }, [canEditHere, editor, resolved, startEditing]);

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
    pendingReceipt = undefined;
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
      setEraseTarget({
        kind: "entry",
        entryId: currentEntry.id,
        name: currentEntry.name,
      });
      setEraseWrite(undefined);
      setDialog("erase");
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
    // A client push would open the file in a side panel that leaves Knowledge no width.
    const file = allowedRouteHref(
      webBase,
      scene.navigation,
      action,
      ["file", "file_link"],
      { spaceId: scene.spaceId },
    );
    if (file && (offline || isBrowserOffline())) {
      setAttachmentOfflineFor(currentEntry?.id);
      return;
    }
    const editRecordId = entryComments?.recordId;
    if (
      file &&
      editRecordId &&
      hasCommentEditDraft(scene.namespaceId, editRecordId, viewerPersonId)
    ) {
      const proceed = () => {
        window.location.assign(file);
      };
      setPendingLeave({ href: file, proceed });
      setDialog("discard");
    } else if (file) window.location.assign(file);
  }

  function closeEditor(dirty: boolean) {
    if (!editor || sendingPublish) return;
    if (editor.cancelHref) {
      leaveWithConfirm(editor.cancelHref);
      return;
    }
    if (
      dirty &&
      (Boolean(editor.proposal) || editor.draft.attachmentFile !== undefined)
    ) {
      setDialog("discard");
      return;
    }
    if (dirty) {
      if (activeOtherTabDraft) {
        setDialog("discard");
        return;
      }
      const sessionId = editor.sessionId ?? 0;
      const expectedRevision =
        draftRevisionRef.current.sessionId === sessionId
          ? draftRevisionRef.current.revision
          : null;
      const existing = readKnowledgeDraft(
        viewerPersonId,
        scene.namespaceId,
        scene.spaceId,
        editor.recordId,
      );
      if (
        !matchesSavedDraft(existing, editor.draft, editor.base, editor.version)
      ) {
        const result = saveKnowledgeDraftIfUnchanged(
          viewerPersonId,
          scene.namespaceId,
          scene.spaceId,
          editor.recordId,
          {
            draft: editor.draft,
            base: editor.base,
            baseVersion: editor.version,
          },
          expectedRevision,
        );
        if (!result.ok) {
          if (result.reason === "conflict") {
            setOtherTabDraft({
              sessionId,
              entryId: editor.recordId,
              current: result.current,
            });
          }
          setDialog("discard");
          return;
        }
        draftRevisionRef.current = {
          sessionId,
          revision: result.entry.revision,
        };
      }
    }
    void leaveBackStep().then(() => {
      releaseLeaveGuard();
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
      pendingReceipt = undefined;
      return;
    }
    const target = receiptTarget(targetHref, entryId);
    if (target === currentReceiptTarget) {
      pendingReceipt = undefined;
      setReceipt(next);
    } else {
      pendingReceipt = { target, value: next };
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

  /** The answer for a file that failed after its entry was moved. */
  function fileLeftBehind(
    landed: LandedEntry,
    detail?: string,
  ): {
    ok: true;
    value: Extract<KnowledgeActionAnswer, { kind: "moved-partial" }>;
  } {
    return {
      ok: true,
      value: {
        kind: "moved-partial",
        ...landed,
        error: detail,
        errorKey: detail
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
    while (received < file.size) {
      const sent = await postUploadPart(webBase, reader, store, file, received);
      if (!sent.ok) {
        if (!sent.retryable) attemptRef.current = undefined;
        const messageKey = sent.status === 401 ? draftSignedOutKey : undefined;
        if (landed) return fileLeftBehind(landed, sent.detail);
        return {
          ok: false as const,
          code: "upload_failed",
          detail: sent.detail,
          messageKey,
        };
      }
      received = sent.received;
      attempt.uploaded = { store: store.storeId, received };
    }
    const reported = await reportEntryFileAction({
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
    // An unanswered report is repeated with the same keys, so it stays unknown.
    if (landed && !reported.ok && reported.code !== "unavailable") {
      return fileLeftBehind(landed, reported.detail);
    }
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
          pendingReceipt = {
            target: currentReceiptTarget,
            value: { tone: "warning", title: message },
          };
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
        pendingReceipt = {
          target: currentReceiptTarget,
          value: { tone: "warning", title: message },
        };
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
        pendingReceipt = {
          target: currentReceiptTarget,
          value: { tone: "warning", title: notMeMessages.previewChanged },
        };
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
      setEraseTarget({
        kind: "entry",
        entryId: currentEntry.id,
        name: currentEntry.name,
      });
      setEraseWrite(undefined);
      setDialog("erase");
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
      setEraseTarget({
        kind: "version",
        entryId: currentEntry.id,
        version: historySelection.n,
        name: currentEntry.name,
      });
      setEraseWrite(undefined);
      setDialog("erase-version");
      return;
    }
    setDialog(next);
  }

  function openProposalErase(
    proposalUuid: string,
    name: string,
    requestKey?: string,
  ) {
    if (!hasEraseAuthority) return;
    setEraseTarget({ kind: "proposal", proposalUuid, name, requestKey });
    setEraseWrite(undefined);
    setDialog("erase-proposal");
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

  const isErasing =
    dialog === "erase" ||
    dialog === "erase-version" ||
    dialog === "erase-proposal";
  const confirmation:
    ReactElement<ComponentProps<typeof EntryConfirmation>> | undefined =
    dialog &&
    ((isErasing && eraseTarget) ||
      dialog === "discard" ||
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
        emailOffered={emailOffered}
        onlyVersion={liveOnlyVersion}
        entryRemoved={Boolean(currentEntry?.removed)}
        waitingChanges={waitingChanges?.count}
        waitingAuthors={waitingChanges?.authors}
        disabled={isErasing ? false : !canWrite && dialog !== "discard"}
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
          setEraseTarget(undefined);
          setEraseWrite(undefined);
          setPendingLeave(undefined);
          if (dialog === "publish") {
            setPublishOutcome(undefined);
            setPublishProposalKey(undefined);
          }
        }}
        onConfirm={async () => {
          if (dialog === "discard") {
            if (editor && !editor.proposal) {
              const sessionId = editor.sessionId ?? 0;
              const expectedRevision =
                draftRevisionRef.current.sessionId === sessionId
                  ? draftRevisionRef.current.revision
                  : null;
              if (expectedRevision !== null) {
                deleteKnowledgeDraftIfMatch(
                  viewerPersonId,
                  scene.namespaceId,
                  scene.spaceId,
                  editor.recordId,
                  expectedRevision,
                );
                draftRevisionRef.current = { sessionId, revision: null };
              }
            }
            setOtherTabDraft(undefined);
            await leaveBackStep(pendingLeave === undefined);
            const nextLeave = pendingLeave;
            setPendingLeave(undefined);
            setEditor(undefined);
            setDialog(undefined);
            attemptRef.current = undefined;
            setUnansweredMarker(undefined);
            releaseLeaveGuard();
            if (nextLeave) {
              if ("href" in nextLeave) {
                pendingReceipt = undefined;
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
            if (!eraseTarget || !hasEraseAuthority || erasingRef.current)
              return undefined;
            const targetKey =
              eraseTarget.kind === "entry"
                ? `erase|entry|${eraseTarget.entryId}|${eraseTarget.name}`
                : eraseTarget.kind === "version"
                  ? `erase|version|${eraseTarget.entryId}|${String(eraseTarget.version)}|${eraseTarget.name}`
                  : `erase|proposal|${eraseTarget.proposalUuid}|${eraseTarget.name}`;
            const key = idempotencyKeyFor(targetKey);
            const unconfirmed = eraseWrite === "unknown";
            const attempt = attemptRef.current;
            const actionStartedAt = Date.now();
            erasingRef.current = true;
            setEraseWrite("sending");
            try {
              const result =
                eraseTarget.kind === "entry"
                  ? await eraseEntryAction({
                      namespace: scene.namespaceId,
                      space: scene.spaceId,
                      entry: eraseTarget.entryId,
                      reader,
                      name: eraseTarget.name,
                      idempotencyKey: key,
                    })
                  : eraseTarget.kind === "version"
                    ? await eraseVersionAction({
                        namespace: scene.namespaceId,
                        space: scene.spaceId,
                        entry: eraseTarget.entryId,
                        version: eraseTarget.version,
                        reader,
                        name: eraseTarget.name,
                        idempotencyKey: key,
                      })
                    : await eraseProposalAction({
                        namespace: scene.namespaceId,
                        space: scene.spaceId,
                        proposal: eraseTarget.proposalUuid,
                        reader,
                        name: eraseTarget.name,
                        idempotencyKey: key,
                      });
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
                if (unconfirmed) {
                  attemptRef.current = attempt;
                  setEraseWrite("unknown");
                  return {
                    kind: "unknown",
                    message: failure?.message,
                  };
                }
                setEraseWrite(
                  failure?.kind === "unknown" ? "unknown" : undefined,
                );
                return failure;
              }
              attemptRef.current = undefined;
              setEraseWrite(undefined);
              setDialog(undefined);
              setEraseTarget(undefined);
              if (
                eraseTarget.kind === "entry" ||
                (eraseTarget.kind === "version" && liveOnlyVersion)
              ) {
                deleteKnowledgeDraftIfMatch(
                  viewerPersonId,
                  scene.namespaceId,
                  scene.spaceId,
                  eraseTarget.entryId,
                  (stored) => stored.savedAt <= actionStartedAt,
                );
                forgetRecentVisits(reader, scene.namespaceId, [
                  eraseTarget.entryId,
                ]);
                setLeaving("away");
                showReceipt(
                  knowledgeBase,
                  {
                    tone: "success",
                    title: t("web.library.client.entryErased"),
                    detail: result.value.notice || undefined,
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
                  detail: result.value.notice || undefined,
                  forProposal: true,
                };
                if (
                  eraseTarget.requestKey &&
                  eraseTarget.requestKey.toLowerCase() !==
                    focusedRequestKey?.toLowerCase()
                ) {
                  const targetHref = `${knowledgeBase}?view=review&request=${encodeURIComponent(eraseTarget.requestKey)}`;
                  // Set pendingReceipt directly: receiptPathKey strips ?request= before remounting.
                  pendingReceipt = {
                    target: receiptTarget(targetHref, undefined),
                    value: proposalReceipt,
                  };
                  navigate(targetHref);
                } else {
                  setReceipt(proposalReceipt);
                  router.refresh();
                }
                return undefined;
              }
              deleteKnowledgeDraftIfMatch(
                viewerPersonId,
                scene.namespaceId,
                scene.spaceId,
                eraseTarget.entryId,
                (stored) => stored.baseVersion === eraseTarget.version,
              );
              setReceipt({
                tone: "success",
                title: t("web.library.client.versionErased"),
                detail: result.value.notice || undefined,
                versionErasedEntryId: eraseTarget.entryId,
              });
              router.refresh();
              return undefined;
            } catch (error) {
              const failure = thrownWrite(error);
              if (unconfirmed) {
                setEraseWrite("unknown");
                return {
                  kind: "unknown",
                  message:
                    "messageKey" in failure
                      ? (refusalText(t, failure) ?? failure.message)
                      : undefined,
                };
              }
              setEraseWrite(failure.kind === "unknown" ? "unknown" : undefined);
              if (failure.kind === "refused") attemptRef.current = undefined;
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
            const actionStartedAt = Date.now();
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
                deleteKnowledgeDraftIfMatch(
                  viewerPersonId,
                  scene.namespaceId,
                  scene.spaceId,
                  removeTarget.entryId,
                  (stored) =>
                    stored.baseVersion <= removeTarget.version &&
                    stored.savedAt <= actionStartedAt,
                );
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
            const actionStartedAt = Date.now();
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
            deleteKnowledgeDraftIfMatch(
              viewerPersonId,
              scene.namespaceId,
              scene.spaceId,
              pinned.entryId,
              (stored) =>
                stored.baseVersion <= pinned.version &&
                stored.savedAt <= actionStartedAt,
            );
            navigateToEntryTarget(
              result.value,
              t("web.library.client.restoredFrom", { version: pinned.from }),
            );
            return undefined;
          }

          if (!editor || editor.pendingConflict || blocked) return undefined;

          if (editor.proposal) {
            return revisedRead
              ? undefined
              : approveEdited(editor, editor.proposal);
          }

          setPublishProposalKey(undefined);
          const submitted = editor;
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
            ...(changed.summary
              ? { summary: submitted.draft.summary.trim() }
              : {}),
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
                  idempotencyKey: idempotencyKeyFor(
                    marker,
                    `path:${writePath}`,
                  ),
                });
              } catch (error) {
                setUnansweredMarker(marker);
                throw error;
              }
            }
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
            setUnansweredMarker(
              settled.code === "unavailable" ? marker : undefined,
            );
            if (!isSameSession(latestEditorRef.current, submitted)) {
              return undefined;
            }
            // The attempt stays, so publishing again sends the rest of the file.
            if (settled.code === "upload_failed") {
              return {
                kind: "refused",
                message:
                  refusalText(t, settled) ??
                  t("web.library.client.uploadFailed", { brand: t("brand") }),
              };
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

          attemptRef.current = undefined;
          setUnansweredMarker(undefined);

          if (settled.value.kind === "moved-partial") {
            const current = latestEditorRef.current;
            if (!current || !isSameSession(current, submitted)) {
              router.refresh();
              return undefined;
            }
            const { path, version, error, errorKey, conflict } = settled.value;
            const errorText = refusalText(t, {
              detail: error,
              messageKey: errorKey,
            });
            const base = {
              ...submitted.base,
              path,
              folder: submitted.draft.folder,
              folderPath: submitted.draft.folderPath,
            };
            setEditor((active) =>
              isSameSession(active, submitted) && active
                ? receiveConflict(
                    { ...active, version, base },
                    conflict,
                    submitted.draft,
                  )
                : active,
            );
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
            if (!isSameSession(current, submitted)) return undefined;
            setDialog(undefined);
            const pending = settled.value;
            setEditor((active) =>
              isSameSession(active, submitted) && active
                ? receiveConflict(active, pending, submitted.draft)
                : active,
            );
            return undefined;
          }

          if (settled.value.kind === "proposed") {
            const closesEditor = isUnchangedDraft(
              latestEditorRef.current,
              submitted,
            );
            if (closesEditor) {
              if (!submitted.proposal) {
                const sessionId = submitted.sessionId ?? 0;
                const expectedRevision =
                  draftRevisionRef.current.sessionId === sessionId
                    ? draftRevisionRef.current.revision
                    : null;
                if (expectedRevision !== null) {
                  deleteKnowledgeDraftIfMatch(
                    viewerPersonId,
                    scene.namespaceId,
                    scene.spaceId,
                    submitted.recordId,
                    expectedRevision,
                  );
                  draftRevisionRef.current = { sessionId, revision: null };
                }
              }
              setOtherTabDraft(undefined);
              await leaveBackStep();
              releaseLeaveGuard();
              skipUnloadRef.current = true;
              setEditor(undefined);
              setDialog(undefined);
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
                      href: entryRouteHref(
                        settled.value.entry?.path ?? writePath,
                      ),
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
            if (isSameSession(current, submitted)) {
              const saved = settled.value;
              setEditor((active) =>
                isSameSession(active, submitted) && active
                  ? {
                      ...active,
                      creating: false,
                      recordId: saved.id,
                      version: saved.version,
                      draft: ontoSavedFiles(
                        active.draft,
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
                    }
                  : active,
              );
              setReceipt({
                tone: saved.removed.length > 0 ? "warning" : "success",
                title:
                  saved.removed.length > 0
                    ? saved.removed.join(" ")
                    : t("web.library.client.savedEarlier"),
              });
            } else {
              pendingReceipt = undefined;
            }
            router.refresh();
            return undefined;
          }

          if (!submitted.proposal) {
            const sessionId = submitted.sessionId ?? 0;
            const expectedRevision =
              draftRevisionRef.current.sessionId === sessionId
                ? draftRevisionRef.current.revision
                : null;
            if (expectedRevision !== null) {
              deleteKnowledgeDraftIfMatch(
                viewerPersonId,
                scene.namespaceId,
                scene.spaceId,
                submitted.recordId,
                expectedRevision,
              );
              draftRevisionRef.current = { sessionId, revision: null };
            }
          }
          setOtherTabDraft(undefined);
          await leaveBackStep();
          releaseLeaveGuard();
          skipUnloadRef.current = true;
          setEditor(undefined);
          setDialog(undefined);
          navigateToEntryTarget(settled.value);
          return undefined;
        }}
      />
    ) : undefined;

  const confirmationPresence = (
    <ConfirmDialogPresence
      selection={confirmation}
      presentation={({ props: { dialog: activeDialog } }) =>
        phone &&
        (activeDialog === "discard" ||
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
    (olderVersion && entryHref) ||
    receipt ||
    copiedMessage ||
    manualCopy,
  );
  const hasBanner = filled(hostBanner) || hasPageNotice;
  const spaceBanner = hasBanner ? (
    <>
      {hostBanner}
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
    pendingReceipt = {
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
    };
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
    if (!editor || !isPersistedDraftKind) return;
    const sessionId = editor.sessionId ?? 0;
    const expectedRevision =
      draftRevisionRef.current.sessionId === sessionId
        ? draftRevisionRef.current.revision
        : null;
    if (expectedRevision !== null) {
      deleteKnowledgeDraftIfMatch(
        viewerPersonId,
        scene.namespaceId,
        scene.spaceId,
        editor.recordId,
        expectedRevision,
      );
      draftRevisionRef.current = { sessionId, revision: null };
    }
    setOtherTabDraft(undefined);
    void leaveBackStep().then(() => {
      releaseLeaveGuard();
      setEditor(undefined);
    });
  }

  function handleLoadOtherTabDraft() {
    if (!editor || !activeOtherTabDraft) return;
    const sessionId = editor.sessionId ?? 0;
    const next = activeOtherTabDraft;
    const livePath = editor.base.path;
    const liveAttachments = editor.base.attachments;
    draftRevisionRef.current = { sessionId, revision: next.revision };
    setOtherTabDraft(undefined);
    setEditor((active) =>
      active && active.sessionId === editor.sessionId
        ? {
            ...active,
            version: next.baseVersion,
            base: rehydrateDraft(next.base, {
              path: livePath,
              attachments: liveAttachments,
            }),
            draft: rehydrateDraft(next.draft, {
              path: livePath,
              attachments: liveAttachments,
            }),
          }
        : active,
    );
  }

  function handleReplaceOtherTabDraft() {
    if (!editor) return;
    const sessionId = editor.sessionId ?? 0;
    const result = saveKnowledgeDraftIfUnchanged(
      viewerPersonId,
      scene.namespaceId,
      scene.spaceId,
      editor.recordId,
      {
        draft: editor.draft,
        base: editor.base,
        baseVersion: editor.version,
      },
      undefined,
    );
    if (result.ok) {
      draftRevisionRef.current = { sessionId, revision: result.entry.revision };
      setOtherTabDraft(undefined);
    }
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
            entryEditorName={editor?.proposal ? editor.base.name : undefined}
            entryEditor={
              editor ? (
                <EntryEditorPage
                  {...scene}
                  webBase={webBase}
                  phone={phone}
                  formId={formId}
                  draftSaved={draftSaved}
                  hasSavedDraft={
                    isPersistedDraftKind &&
                    (draftSaved ||
                      activeSavedDraft !== undefined ||
                      (savedEntryDraft !== undefined &&
                        editor.recordId === currentEntry?.id))
                  }
                  onDeleteDraft={
                    isPersistedDraftKind ? handleDeleteDraft : undefined
                  }
                  draftNotice={
                    activeOtherTabDraft ? (
                      <Notice
                        tone="warning"
                        role="status"
                        action={{
                          label: t("web.library.editor.loadOtherTabDraft"),
                          onClick: handleLoadOtherTabDraft,
                        }}
                      >
                        {t("web.library.editor.draftConflictOtherTab")}{" "}
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={handleReplaceOtherTabDraft}
                        >
                          {t("web.library.editor.replaceOtherTabDraft")}
                        </Button>
                      </Notice>
                    ) : undefined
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
                    setEditor((current) => {
                      if (current?.proposal && revised && revisedRead) {
                        return {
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
                        };
                      }
                      if (!current?.pendingConflict) return current;
                      const { version, conflict } = current.pendingConflict;
                      return {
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
                    });
                  }}
                  onUndoUseLatest={
                    editor.beforeUsingLatest &&
                    (() => {
                      setEditor((current) =>
                        current?.beforeUsingLatest
                          ? {
                              ...current,
                              ...current.beforeUsingLatest,
                              beforeUsingLatest: undefined,
                            }
                          : current,
                      );
                    })
                  }
                  mergedBy={
                    savedConflict?.merged === undefined
                      ? undefined
                      : (savedConflict.conflict.who ?? "")
                  }
                  removed={removedEntry}
                  onKeepAsNew={() => {
                    setEditor((current) => {
                      if (!current) return current;
                      const base: Draft = {
                        folder: current.draft.folder,
                        folderPath: current.draft.folderPath,
                        name: "",
                        summary: "",
                        body: "",
                        rule: false,
                      };
                      return {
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
                    });
                    attemptRef.current = undefined;
                    setUnansweredMarker(undefined);
                  }}
                  onUpdate={(draft) => {
                    setEditor((current) =>
                      current
                        ? { ...current, draft, beforeUsingLatest: undefined }
                        : current,
                    );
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
