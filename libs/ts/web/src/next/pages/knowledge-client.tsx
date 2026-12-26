"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import Link from "next/link";
import { notFound, useRouter } from "next/navigation";
import { OpenedSignal, Opening } from "../../shell/opening";
import {
  cloneElement,
  startTransition,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type Dispatch,
  type ReactElement,
  type ReactNode,
  type SetStateAction,
} from "react";

import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link as UiLink } from "@lorebay/ui/link";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { X } from "lucide-react";

import type { WebMessageKey } from "../../../messages";
import { routePath, type RouteId } from "../../routes";
import type { ResolvedKnowledge } from "../../server/knowledge";
import type { RecordPinState } from "../../server/record-pin-read";
import type {
  KnowledgeReviewData,
  readWayToChange,
} from "../../server/knowledge-review";
import {
  newIdempotencyKey,
  refusalText,
  thrownWrite,
} from "../../shell/action-result";
import { leaveBackStep, useBackStep } from "../../shell/back-step";
import { ConfirmDialogPresence } from "../../shell/confirm-dialog-presence";
import { copyText } from "../../shell/copy-text";
import { useAppNavigate } from "../../shell/navigation";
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
import { HoldMove } from "../layouts/moved-address";
import { useSpacePanelKept } from "../layouts/space-panel";
import {
  customFolderPathSegments,
  draftChanges,
  hasDraftChanges,
  rebaseDraft,
  ruleImpact,
  slugifyKnowledgeSegment,
  type Draft,
  type EntryParts,
} from "../../views/spaces/knowledge/editor/entry-draft";
import {
  EntryConfirmation,
  EntryEditorActions,
  EntryEditorPage,
  EntryHistory,
  EntryHistoryActions,
  historyActionsFor,
  type EntryDialog,
} from "../../views/spaces/knowledge/editor/entry-workflow";
import {
  KnowledgeView,
  type KnowledgeFocusStore,
} from "../../views/spaces/knowledge/library/knowledge-view";
import {
  entriesIn,
  folderPathLabel,
  knowledgeFolderOptions,
  knowledgeHref,
  knowledgeLinks,
  levelsAt,
  type Folder,
  type KnowledgeOrder,
  type Location,
} from "../../views/spaces/knowledge/library/model";
import { FocusedReview } from "../../views/spaces/knowledge/review/focused-review";
import { previewLibrary } from "../../views/spaces/knowledge/review/review-preview";
import {
  knowledgeRootName,
  type Decision,
  type Decisions,
  type ReviewContext,
  type ReviewProposal,
} from "../../views/spaces/knowledge/review/review-model";
import { ReviewView } from "../../views/spaces/knowledge/review/review-view";
import {
  approveProposalAction,
  declineProposalAction,
  dismissProposalAction,
  withdrawProposalAction,
  editEntryAction,
  moveEntryAction,
  removeEntryAction,
  restoreEntryAction,
  writeEntryAction,
  type KnowledgeConflict,
} from "../actions/knowledge";
import css from "./knowledge.module.css";
import { personalContextSource } from "./personal-context-source";
import { filled } from "../../slots";
import { usePhone } from "./use-phone";
import { useRecordPin } from "./use-record-pin";
import { useLocaleScope, type LocaleScope } from "./use-locale-scope";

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
  /** The space is archived or held. */
  readOnly?: boolean;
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
  review?: KnowledgeReviewData;
  wayToChange?: Awaited<ReturnType<typeof readWayToChange>>;
  reviewMode: boolean;
  focusedRequestKey?: string;
  today: string;
  needsTool: boolean;
  /** A host's line, above the page's own notices. */
  hostBanner?: ReactNode;
}

type EditorSession = {
  creating: boolean;
  namesFolder?: boolean;
  recordId: string;
  recordKey?: string;
  version: number;
  base: Draft;
  draft: Draft;
  pendingConflict?: KnowledgeConflict;
};

type ReceiptTitle = { key: WebMessageKey; values?: { version: number } };

type ReviewOutcome = {
  detail?: string;
  messageKey?: WebMessageKey;
  scope?: LocaleScope;
} & (
  | { kind: "refused"; fallbackKey: WebMessageKey }
  | { kind: "pending" | "unknown" }
);

type WriteRefusal = {
  ok: false;
  code: string;
  detail?: string;
  messageKey?: WebMessageKey;
};

function reviewOutcomeText(
  t: Translate,
  scope: LocaleScope,
  outcome: ReviewOutcome | undefined,
): GoalDecisionResult {
  if (!outcome) return undefined;
  const message = refusalText(t, {
    messageKey: outcome.messageKey,
    detail: outcome.scope === scope ? outcome.detail : undefined,
  });
  return outcome.kind === "refused"
    ? {
        kind: "refused",
        message: message ?? t(outcome.fallbackKey, { brand: t("brand") }),
      }
    : { kind: outcome.kind, message };
}

type BannerReceipt = {
  tone: "success" | "warning" | "info";
  title?: ReceiptTitle;
  detail?: string;
  detailScope?: LocaleScope;
  backHref?: string;
  backLabel?: WebMessageKey;
  /** Where the reader finds what they just sent. */
  seeHref?: string;
  /** Holds the page while its address is empty. */
  keeps?: boolean;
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

function takeMatchingPendingReceipt(
  target: string,
  scope: LocaleScope,
): BannerReceipt | undefined {
  if (pendingReceipt?.target !== target) return;
  const { value } = pendingReceipt;
  if (!value.detail) return value;
  if (value.detailScope?.locale === scope.locale) {
    return { ...value, detailScope: scope };
  }
  if (value.title) {
    return { ...value, detail: undefined, detailScope: undefined };
  }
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

type WorkspaceProps = Omit<KnowledgeClientProps, "resolved" | "address"> & {
  resolved: ResolvedKnowledge;
  gone: boolean;
  replaced: boolean;
  editor?: EditorSession;
  setEditor: Dispatch<SetStateAction<EditorSession | undefined>>;
  focusStore: KnowledgeFocusStore | undefined;
};

export function KnowledgeClient({ address, ...props }: KnowledgeClientProps) {
  const { scene, reviewMode, focusedRequestKey } = props;
  return (
    <KnowledgeAddress
      key={viewStateKey(
        scene.namespace,
        address,
        reviewMode,
        focusedRequestKey,
      )}
      {...props}
    />
  );
}

function KnowledgeAddress({
  resolved,
  ...props
}: Omit<KnowledgeClientProps, "address">) {
  const { knowledgeFocus } = useSpacePanelKept();
  const [held, setHeld] = useState(resolved);
  const [editor, setEditor] = useState<EditorSession>();
  const replaced =
    editor !== undefined &&
    held?.mode === "entry" &&
    resolved !== undefined &&
    (resolved.mode !== "entry" || resolved.entry.id !== held.entry.id);
  if (!replaced && resolved && resolved !== held) setHeld(resolved);
  const shown = replaced ? held : (resolved ?? held);
  if (!shown) notFound();
  const routeKey = viewStateKey(
    shown.mode,
    shown.path.join("/").toLowerCase(),
    shown.mode === "entry" || shown.mode === "history" ? shown.entry.id : null,
    shown.mode === "history" ? shown.selected : null,
  );

  return (
    <KnowledgeWorkspace
      key={routeKey}
      {...props}
      resolved={shown}
      gone={!resolved || replaced}
      replaced={replaced}
      editor={editor}
      setEditor={setEditor}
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

function KnowledgeWorkspace({
  scene,
  webBase,
  spaceName,
  role,
  readOnly,
  pin,
  personalContext,
  viewer,
  resolved,
  gone,
  replaced,
  editor,
  setEditor,
  reader,
  review,
  wayToChange,
  reviewMode,
  focusedRequestKey,
  today,
  needsTool,
  hostBanner,
  focusStore,
}: WorkspaceProps) {
  const t = useTranslations();
  const scope = useLocaleScope();
  const format = useFormats();
  const rootName = knowledgeRootName(t);
  const router = useRouter();
  const navigate = useAppNavigate();
  const phone = usePhone();
  const offlineRetry = useContext(FrameOfflineRetry);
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
    JSON.stringify([
      reader,
      scene.namespaceId,
      scene.spaceId,
      entryId,
      receiptPathKey(href),
    ]);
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

  const contextSource = useMemo(
    () =>
      personalContext
        ? personalContextSource(
            { webBase, namespace: scene.namespaceId, space: scene.spaceId },
            () => {
              router.refresh();
            },
          )
        : undefined,
    [personalContext, router, scene.namespaceId, scene.spaceId, webBase],
  );
  const [query, setQuery] = useState("");
  const [order, setOrder] = useState<KnowledgeOrder>("name");
  const [dialog, setDialog] = useState<EntryDialog | undefined>(undefined);
  const conflict = editor?.pendingConflict?.conflict;
  const [pendingLocation, setPendingLocation] = useState<Location | undefined>(
    undefined,
  );
  const [receipt, setReceipt] = useState<BannerReceipt | undefined>(() =>
    takeMatchingPendingReceipt(currentReceiptTarget, scope),
  );
  if (receipt?.detailScope && receipt.detailScope !== scope) {
    setReceipt(
      receipt.title
        ? { ...receipt, detail: undefined, detailScope: undefined }
        : undefined,
    );
  }
  const [kept, setKept] = useState(false);
  // "away": the draft closed for another address. "back": it closed for this one, which may still be empty.
  const [leaving, setLeaving] = useState<"away" | "back">();
  const [localDecisions, setLocalDecisions] = useState<
    Record<string, Decision>
  >({});
  const [settledProposals, setSettledProposals] = useState<
    Record<string, ReviewProposal>
  >({});
  const [focusResult, setFocusResult] = useState<ReviewOutcome>();
  const focusOutcome = reviewOutcomeText(t, scope, focusResult);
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
  const [copiedLink, setCopiedLink] = useState(false);
  const [manualCopy, setManualCopy] = useState<string | undefined>(undefined);

  useEffect(() => {
    if (pendingReceipt?.target === currentReceiptTarget) {
      pendingReceipt = undefined;
    }
  }, [currentReceiptTarget]);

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
  }, []);

  const holdMove = useContext(HoldMove);
  const editing = editor !== undefined;
  useEffect(() => (editing ? holdMove() : undefined), [editing, holdMove]);
  const unsaved =
    editor !== undefined && hasDraftChanges(editor.draft, editor.base);
  useEffect(() => {
    if (!unsaved) return;
    const ask = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener("beforeunload", ask);
    return () => {
      window.removeEventListener("beforeunload", ask);
    };
  }, [unsaved]);
  useBackStep(editor !== undefined, true, () => {
    if (unsaved) {
      setDialog("discard");
      return true;
    }
    setEditor(undefined);
    return false;
  });

  const attemptRef = useRef<
    { marker: string; keys: Map<string, string> } | undefined
  >(undefined);
  const latestEditorRef = useRef(editor);
  useEffect(() => {
    latestEditorRef.current = editor;
  }, [editor]);
  const canWrite =
    !readOnly &&
    scene.navigation.permissions?.has("write_content") === true &&
    role !== null &&
    role !== "viewer";
  const contributor = role === "contributor";
  const olderVersion =
    resolved.mode === "entry" ? resolved.olderVersion : undefined;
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
      archived: Boolean(readOnly),
      held: false,
    },
    record: canShowEntryPin
      ? { id: resolved.entry.id, objectName: resolved.entry.name }
      : undefined,
    pin,
  });
  const canEditHere = canWrite && !olderVersion && !gone;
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
      folder: folderLabel(resolved.root, resolved.path, rootName),
      folderPath: [...resolved.path],
      name: "",
      summary: "",
      body: "",
      rule: false,
    };
    setDialog(undefined);
    setEditor({
      creating: true,
      namesFolder,
      recordId: "new",
      version: 1,
      base,
      draft: base,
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
    const base: Draft = {
      path: [...resolved.path, resolved.entry.slug ?? resolved.entry.id].join(
        "/",
      ),
      folder: folderLabel(resolved.root, resolved.path, rootName),
      folderPath: [...resolved.path],
      name: resolved.entry.name,
      summary: resolved.entry.summary,
      body: resolved.entry.body,
      rule: Boolean(resolved.entry.rule),
    };
    setDialog(undefined);
    setEditor({
      creating: false,
      recordId: resolved.entry.id,
      recordKey: resolved.key,
      version: resolved.version ?? 1,
      base,
      draft: base,
    });
  }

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

  function openReview() {
    leaveEditorFor(() => {
      navigate(`${knowledgeBase}?view=review`);
    });
  }

  const changeHref =
    wayToChange && wayToChange.entryId === currentEntry?.id
      ? wayToChange.request && entryHref
        ? `${entryHref}?request=${encodeURIComponent(wayToChange.request)}`
        : `${knowledgeBase}?view=review`
      : undefined;
  const changeLink = changeHref
    ? {
        label: wayToChange?.approves
          ? t("web.library.client.review")
          : t("web.library.client.seeYourChange"),
        href: changeHref,
        open: () => {
          leaveEditorFor(() => {
            navigate(changeHref);
          });
        },
      }
    : undefined;

  function navigateToLocation(next: Location) {
    pendingReceipt = undefined;
    const sameTarget =
      next.path.join("/") === resolved.path.join("/") &&
      next.entryId === currentEntry?.id;
    if (sameTarget) {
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
        target
          ? knowledgeHref(
              knowledgeBase,
              levelsAt(resolved.root, target.canonicalPath ?? next.path),
              target,
            )
          : knowledgeHref(knowledgeBase, levelsAt(resolved.root, next.path)),
      );
    });
  }

  function handleLocation(next: Location) {
    if (editor && hasDraftChanges(editor.draft, editor.base)) {
      setPendingLocation(next);
      setDialog("discard");
      return;
    }
    navigateToLocation(next);
  }

  function handleAction(action: string) {
    if (action === "/new-entry" || action === "/new-folder") {
      openCreateEditor(action === "/new-folder");
      return;
    }
    if (action === "/edit") {
      openEditEditor();
      return;
    }
    if (
      action === "/remove" &&
      canEditHere &&
      !contributor &&
      currentEntry &&
      !currentEntry.removed
    ) {
      setDialog("remove");
      return;
    }
    if (action === "/review") {
      openReview();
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
      const href = /^https?:\/\//iu.test(entryHref)
        ? entryHref
        : new URL(entryHref, window.location.origin).href;
      void copyText(href).then(
        () => {
          setManualCopy(undefined);
          setCopiedLink(true);
        },
        () => {
          setManualCopy(href);
          setCopiedLink(false);
        },
      );
    }
  }

  const inlineConfirmation =
    !phone && (dialog === "publish" || dialog === "restore");
  const editorActionsProps = editor && {
    phone,
    formId,
    spaceName,
    base: editor.base,
    draft: editor.draft,
    contributor,
    restriction: impact.restriction,
    conflict: Boolean(conflict),
    onClose: (dirty: boolean) => {
      if (dirty) setDialog("discard");
      else {
        setEditor(undefined);
      }
    },
  };
  const historySelection =
    resolved.mode === "history"
      ? resolved.versions.find((item) => item.n === resolved.selected)
      : undefined;
  const historyActions =
    phone && resolved.mode === "history" && entryHref && !dialog
      ? historyActionsFor(
          historySelection ?? resolved.versions[0],
          resolved.currentVersion,
          canWrite,
          () => false,
        )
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

  function focusConfirmTrigger(kind: "publish" | "restore") {
    if (!inlineConfirmation) return;
    requestAnimationFrame(() => {
      document
        .querySelector<HTMLButtonElement>(
          `[data-knowledge-view] button[data-confirm="${kind}"]:not(:disabled)`,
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
    };
  }

  function showReceipt(
    targetHref: string,
    next: Omit<BannerReceipt, "detailScope"> | undefined,
    entryId = currentEntry?.id,
  ) {
    if (!next) {
      pendingReceipt = undefined;
      return;
    }
    const value: BannerReceipt = {
      ...next,
      detailScope: next.detail ? scope : undefined,
    };
    const target = receiptTarget(targetHref, entryId);
    if (target === currentReceiptTarget) setReceipt(value);
    else pendingReceipt = { target, value };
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
      destination?: { href: string; entryId: string };
    },
  ) {
    const href = destination?.href ?? currentUrlPath;
    showReceipt(
      href,
      {
        tone: removed.length > 0 ? "warning" : "success",
        title: {
          key: creating
            ? "web.library.client.sentForApprovalNew"
            : "web.library.client.sentForApproval",
        },
        detail: removed.join(" ") || undefined,
        backHref,
        backLabel: creating
          ? "web.library.client.backToFolder"
          : "web.library.client.backToEntry",
        seeHref: requestKey
          ? `${knowledgeBase}?view=review&request=${encodeURIComponent(requestKey)}`
          : undefined,
        keeps: true,
      },
      destination?.entryId,
    );
    if (receiptPathKey(href) === receiptPathKey(currentUrlPath)) {
      router.refresh();
    } else {
      setLeaving("away");
      navigate(href);
    }
  }

  function writeFailure(
    result: WriteRefusal,
    fallbackKey: WebMessageKey,
    refreshOnRefusal = false,
  ): ReviewOutcome {
    const refusal = {
      detail: result.detail,
      messageKey: result.messageKey,
      scope,
    };
    if (result.code !== "unavailable") {
      attemptRef.current = undefined;
      if (refreshOnRefusal) router.refresh();
      return { kind: "refused", fallbackKey, ...refusal };
    }
    return { kind: "unknown", ...refusal };
  }

  function finishWriteFailure(
    result: WriteRefusal,
    fallbackKey: WebMessageKey,
    refreshOnRefusal = false,
  ): GoalDecisionResult {
    return reviewOutcomeText(
      t,
      scope,
      writeFailure(result, fallbackKey, refreshOnRefusal),
    );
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
    title?: ReceiptTitle,
  ) {
    const targetHref = entryRouteHref(path);
    showReceipt(
      targetHref,
      removed.length > 0
        ? { tone: "warning", detail: removed.join(" ") }
        : title && { tone: "success", title },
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

  const confirmation:
    ReactElement<ComponentProps<typeof EntryConfirmation>> | undefined =
    dialog &&
    (editor || dialog === "restore" || dialog === "remove") &&
    confirmationBaseDraft &&
    confirmationDraft ? (
      <EntryConfirmation
        {...scene}
        webBase={webBase}
        recordId={editor?.recordId ?? currentEntry?.id ?? "entry"}
        revision={
          editor?.version ??
          (resolved.mode === "entry"
            ? resolved.version
            : resolved.mode === "history"
              ? resolved.currentVersion
              : undefined) ??
          1
        }
        dialog={dialog}
        spaceName={spaceName}
        creating={editor?.creating}
        entryLinks={entryLinks}
        name={
          editor?.draft.name ||
          confirmationBaseDraft.name ||
          t("web.library.client.entryFallback")
        }
        base={confirmationBaseDraft}
        draft={confirmationDraft}
        version={historySelection}
        phone={phone}
        contributor={contributor}
        ruleLimit={{ used: 0, max: 0 }}
        onClose={() => {
          setDialog(undefined);
          setPendingLocation(undefined);
          if (dialog === "publish") focusConfirmTrigger("publish");
          if (dialog === "restore") focusConfirmTrigger("restore");
        }}
        onConfirm={async () => {
          if (dialog === "discard") {
            await leaveBackStep();
            const nextLocation = pendingLocation;
            setPendingLocation(undefined);
            setEditor(undefined);
            setDialog(undefined);
            attemptRef.current = undefined;
            if (nextLocation) navigateToLocation(nextLocation);
            return undefined;
          }

          if (dialog === "remove") {
            if (!currentEntry) return undefined;
            const version =
              resolved.mode === "entry" ? (resolved.version ?? 1) : 1;
            const key = idempotencyKeyFor(
              `remove|${currentEntry.id}|${String(version)}`,
            );
            const result = await removeEntryAction({
              namespace: scene.namespaceId,
              space: scene.spaceId,
              entry: currentEntry.id,
              version,
              idempotencyKey: key,
            });
            if (!result.ok) {
              return finishWriteFailure(
                result,
                "web.library.client.removeFailed",
                true,
              );
            }
            attemptRef.current = undefined;
            setDialog(undefined);
            if (result.value.kind === "proposed") {
              applyProposedReceipt(result.value, { backHref: entryHref });
              return undefined;
            }
            if ("path" in result.value && entryHref) {
              showReceipt(
                entryHref,
                result.value.removed.length > 0
                  ? { tone: "warning", detail: result.value.removed.join(" ") }
                  : {
                      tone: "success",
                      title: { key: "web.library.client.entryRemoved" },
                    },
              );
              router.refresh();
            }
            return undefined;
          }

          if (dialog === "restore") {
            if (!currentEntry) return undefined;
            const from = historySelection?.from ?? historySelection?.n ?? 1;
            const latestVersion =
              resolved.mode === "history" ? (resolved.currentVersion ?? 1) : 1;
            const key = idempotencyKeyFor(
              `restore|${currentEntry.id}|${String(from)}|${String(latestVersion)}`,
            );
            const result = await restoreEntryAction({
              namespace: scene.namespaceId,
              space: scene.spaceId,
              entry: currentEntry.id,
              from,
              version: latestVersion,
              idempotencyKey: key,
            });
            if (!result.ok) {
              return finishWriteFailure(
                result,
                "web.library.client.restoreFailed",
                true,
              );
            }
            attemptRef.current = undefined;
            setDialog(undefined);
            if (result.value.kind === "proposed") {
              applyProposedReceipt(result.value, { backHref: entryHref });
              return undefined;
            }
            if (result.value.kind === "entry") {
              navigateToEntryTarget(result.value, {
                key: "web.library.client.restoredFrom",
                values: { version: from },
              });
            }
            return undefined;
          }

          if (dialog !== "publish" || !editor || editor.pendingConflict)
            return undefined;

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

          const marker = [
            submitted.creating ? "create" : submitted.recordId,
            submitted.version,
            (submitted.draft.folderPath ?? [submitted.draft.folder]).join("/"),
            submitted.draft.name,
            submitted.draft.summary,
            submitted.draft.body,
          ].join("|");
          const idempotencyKey = idempotencyKeyFor(marker);
          const changed = draftChanges(submitted.draft, submitted.base);
          const folderChanged = !submitted.creating && changed.folder;

          let writePath = "";
          if (submitted.creating) {
            const built = buildEntryPath(t, submitted.draft);
            if (!built.ok) {
              return { kind: "refused", message: built.error };
            }
            writePath = built.path;
          }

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

          if (
            !submitted.creating &&
            !changed.name &&
            !changed.summary &&
            !changed.body &&
            !folderChanged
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
          };

          const result = submitted.creating
            ? await writeEntryAction({
                reader,
                namespace: scene.namespaceId,
                space: scene.spaceId,
                path: writePath,
                name: submitted.draft.name.trim(),
                summary: submitted.draft.summary.trim(),
                content: submitted.draft.body,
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

          setReceipt((shown) => (shown?.refusal ? undefined : shown));

          if (!result.ok) {
            if (!isSameSession(latestEditorRef.current, submitted)) {
              return undefined;
            }
            return finishWriteFailure(result, "web.library.client.saveFailed");
          }

          attemptRef.current = undefined;

          if (result.value.kind === "moved-partial") {
            const current = latestEditorRef.current;
            if (!current || !isSameSession(current, submitted)) {
              router.refresh();
              return undefined;
            }
            const { path, version, error, errorKey, conflict } = result.value;
            setEditor((active) =>
              isSameSession(active, submitted) && active
                ? {
                    ...active,
                    version,
                    pendingConflict: conflict,
                    base: {
                      ...submitted.base,
                      path,
                      folder: submitted.draft.folder,
                      folderPath: submitted.draft.folderPath,
                    },
                  }
                : active,
            );
            setDialog(undefined);
            setReceipt(
              errorKey || error
                ? {
                    tone: "warning",
                    title: errorKey ? { key: errorKey } : undefined,
                    detail: errorKey ? undefined : error,
                    detailScope: errorKey ? undefined : scope,
                    refusal: true,
                  }
                : undefined,
            );
            router.refresh();
            return undefined;
          }

          if (result.value.kind === "conflict") {
            const current = latestEditorRef.current;
            if (!isSameSession(current, submitted)) return undefined;
            setDialog(undefined);
            const { version, conflict } = result.value;
            setEditor((active) =>
              isSameSession(active, submitted) && active
                ? { ...active, pendingConflict: { version, conflict } }
                : active,
            );
            return undefined;
          }

          if (result.value.kind === "proposed") {
            const closesEditor = isUnchangedDraft(
              latestEditorRef.current,
              submitted,
            );
            if (closesEditor) {
              await leaveBackStep();
              setEditor(undefined);
              setDialog(undefined);
            }
            const backHref = submitted.creating
              ? folderHref
              : entryRouteHref(submitted.base.path);
            applyProposedReceipt(result.value, {
              backHref,
              creating: submitted.creating,
              destination:
                closesEditor && !submitted.creating && submitted.base.path
                  ? { href: backHref, entryId: submitted.recordId }
                  : undefined,
            });
            return undefined;
          }

          const current = latestEditorRef.current;
          if (!isUnchangedDraft(current, submitted)) {
            if (isSameSession(current, submitted)) {
              const saved = result.value;
              setEditor((active) =>
                isSameSession(active, submitted) && active
                  ? {
                      ...active,
                      creating: false,
                      recordId: saved.id,
                      version: saved.version,
                      base: { ...submitted.draft, path: saved.path },
                    }
                  : active,
              );
              setReceipt({
                tone: saved.removed.length > 0 ? "warning" : "success",
                ...(saved.removed.length > 0
                  ? { detail: saved.removed.join(" "), detailScope: scope }
                  : { title: { key: "web.library.client.savedEarlier" } }),
              });
            } else {
              pendingReceipt = undefined;
            }
            router.refresh();
            return undefined;
          }

          await leaveBackStep();
          setEditor(undefined);
          setDialog(undefined);
          navigateToEntryTarget(result.value);
          return undefined;
        }}
      />
    ) : undefined;

  const confirmationPresence = (
    <ConfirmDialogPresence
      selection={inlineConfirmation ? undefined : confirmation}
      presentation={({ props: { dialog: activeDialog } }) =>
        phone && (activeDialog === "discard" || activeDialog === "remove")
          ? "sheet"
          : "dialog"
      }
    >
      {(modal, presence) => cloneElement(modal, { presence })}
    </ConfirmDialogPresence>
  );

  const hasPageNotice = Boolean(
    (olderVersion && entryHref) || receipt || copiedLink || manualCopy,
  );
  const hasBanner = filled(hostBanner) || hasPageNotice;
  const spaceBanner = hasBanner ? (
    <>
      {hostBanner}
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
              followRouteLink(event, entryHref, navigate);
            }}
          >
            {t("web.library.client.viewCurrentVersion")}
          </UiLink>
        </Notice>
      )}
      {receipt && (
        <Notice role="status" tone={receipt.tone}>
          {receipt.title &&
            t(receipt.title.key, {
              brand: t("brand"),
              ...receipt.title.values,
            })}
          {receipt.title && receipt.detail ? " · " : ""}
          {receipt.detail}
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
                      followRouteLink(event, receipt.backHref, navigate);
                    }
                  }}
                >
                  {t(receipt.backLabel)}
                </UiLink>
              </>
            )}
          {receipt.seeHref && !reviewMode && (
            <>
              {" "}
              <UiLink
                variant="prose"
                render={<Link href={receipt.seeHref} />}
                onClick={(event) => {
                  if (receipt.seeHref) {
                    followRouteLink(event, receipt.seeHref, navigate);
                  }
                }}
              >
                {t("web.library.client.seeYourChange")}
              </UiLink>
            </>
          )}
        </Notice>
      )}
      {copiedLink && (
        <Notice role="status" tone="success">
          {t("web.library.client.linkCopied")}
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
  const mergedProposals = useMemo(() => {
    if (!review) return [];
    const live = new Set(review.proposals.map((p) => p.id));
    return [
      ...review.proposals.map((p) =>
        revisedProposals.has(p.id) && !p.condition
          ? { ...p, condition: "revised" as const }
          : p,
      ),
      ...Object.values(settledProposals).filter((p) => !live.has(p.id)),
    ].map((p) => withTakenBack(p, takenBack, viewer.name));
  }, [review, revisedProposals, settledProposals, takenBack, viewer.name]);

  // Sticky: typing the text back must not drop the page.
  const keepDraft = editor !== undefined && (kept || unsaved || replaced);
  if (gone && keepDraft && !kept) setKept(true);
  if (kept && !editor) setKept(false);
  if (receipt?.refusal && !editor) setReceipt(undefined);
  if (leaving === "back" && !gone) setLeaving(undefined);
  const keep = leaving !== undefined || Boolean(receipt?.keeps) || keepDraft;
  if (gone && !keep) notFound();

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
      navigation: scene.navigation,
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
  ): Promise<ReviewOutcome | undefined> {
    const entries = Object.entries(results).filter(
      (entry): entry is [string, Decision] => entry[1] !== undefined,
    );
    for (const [changeId, decision] of entries) {
      const binding = review?.bindings[changeId];
      if (!binding) continue;
      const key = idempotencyKeyFor(
        `${decision.kind}|${binding.proposalUuid}|${binding.hash}|${decision.declineValue?.selectedId ?? ""}|${decision.declineValue?.text ?? ""}`,
      );
      const common = {
        namespace: scene.namespaceId,
        space: scene.spaceId,
        proposal: binding.proposalUuid,
        hash: binding.hash,
        idempotencyKey: key,
      };
      const outcome =
        decision.kind === "approved"
          ? await approveProposalAction(common)
          : binding.dismissal === "dismiss"
            ? await dismissProposalAction({
                namespace: scene.namespaceId,
                space: scene.spaceId,
                proposal: binding.proposalUuid,
                idempotencyKey: key,
              })
            : await declineProposalAction({
                ...common,
                reader,
                selectedId: decision.declineValue?.selectedId ?? null,
                text: decision.declineValue?.text,
              });
      if (!outcome.ok) {
        if (outcome.code === "knowledge.proposal_changed") {
          setRevisedProposals((previous) => new Set(previous).add(proposal.id));
        } else if (outcome.code === "request.already_withdrawn") {
          router.refresh();
        }
        return writeFailure(outcome, "web.library.client.decisionFailed", true);
      }
      attemptRef.current = undefined;
      if (outcome.value.kind === "waiting") {
        router.refresh();
        return {
          kind: "pending",
          detail: outcome.value.detail,
          messageKey: outcome.value.messageKey,
          scope,
        };
      }
      // The refreshed list carries no bodies; keep the ones loaded before the decision so the settled preview still shows them.
      setSettledBodies((prev) => rememberBodies(resolved.root, new Map(prev)));
      setSettledProposals((prev) => ({ ...prev, [proposal.id]: proposal }));
      setLocalDecisions((previous) => ({
        ...previous,
        [changeId]: {
          ...decision,
          recordedBy: { reviewer: { kind: "person", ...viewer }, at: today },
        },
      }));
    }
    router.refresh();
    return undefined;
  }

  async function takeBack(
    proposal: ReviewProposal,
    changeId: string,
  ): Promise<ReviewOutcome | undefined> {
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
      return writeFailure(result, "web.library.client.takeBackFailed", true);
    }
    attemptRef.current = undefined;
    setSettledBodies((prev) => rememberBodies(resolved.root, new Map(prev)));
    setSettledProposals((prev) => ({ ...prev, [proposal.id]: proposal }));
    setTakenBack((previous) => new Set(previous).add(changeId));
    router.refresh();
    return undefined;
  }

  const focusedProposal =
    !reviewMode && focusedRequestKey
      ? mergedProposals.find((p) => p.id === focusedRequestKey)
      : undefined;

  if (reviewMode && review) {
    return (
      <ReviewView
        {...scene}
        webBase={webBase}
        proposals={mergedProposals}
        decisions={mergedDecisions}
        otherWaits={review.otherWaits}
        phone={phone}
        initial={focusedRequestKey}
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
        editOnApprove={false}
        approveAll={false}
        context={buildReviewContext}
        spaceBanner={spaceBanner}
        onEntry={(id) => {
          const href = entryUrlById.get(id);
          if (href) navigate(href);
        }}
        onBack={() => {
          navigate(knowledgeBase);
        }}
        onSettle={async (proposal, results) =>
          reviewOutcomeText(t, scope, await settleProposal(proposal, results))
        }
        onTakeBack={
          canWrite
            ? async (proposal, changeId) =>
                reviewOutcomeText(t, scope, await takeBack(proposal, changeId))
            : undefined
        }
      />
    );
  }

  const focusedWaiting =
    review?.focusedKey && review.waitingOnViewer[review.focusedKey];

  const focusNode = focusedProposal && (
    <FocusedReview
      key={focusedProposal.id}
      proposal={focusedProposal}
      decisions={mergedDecisions}
      opening={{ viewed: [] }}
      context={buildReviewContext(focusedProposal)}
      phone={phone}
      focusOnOpen
      arrangeConfirmation
      editOnApprove={false}
      approveAll={false}
      outcome={phone ? focusOutcome : undefined}
      backHref={entryHref}
      onBack={() => {
        if (entryHref) navigate(entryHref);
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
          .then(setFocusResult, (error: unknown) => {
            const answer = thrownWrite(error);
            setFocusResult(
              answer.kind === "refused"
                ? {
                    kind: "refused",
                    fallbackKey: answer.messageKey,
                  }
                : answer,
            );
          })
          .finally(() => {
            decidingRef.current.delete(marker);
          });
      }}
      onApproveAll={() => {}}
      onTakeBack={
        canWrite
          ? async (proposal, changeId) => {
              setFocusResult(undefined);
              const outcome = await takeBack(proposal, changeId);
              if (outcome?.kind !== "refused") {
                return reviewOutcomeText(t, scope, outcome);
              }
              setFocusResult(outcome);
              return undefined;
            }
          : undefined
      }
    />
  );

  return (
    <>
      {currentEntry && (
        <Opening
          namespace={scene.namespaceId}
          space={scene.spaceId}
          object={{ kind: "knowledge", id: currentEntry.id }}
          request={review?.focusedRequestId}
        />
      )}
      {focusedWaiting && (
        <OpenedSignal namespace={scene.namespaceId} request={focusedWaiting} />
      )}
      <KnowledgeView
        {...scene}
        webBase={webBase}
        spaceName={spaceName}
        root={resolved.root}
        edge={readOnly ? "readonly" : undefined}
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
        phone={phone}
        canReview={canWrite && Boolean(review)}
        waiting={review?.waiting}
        own={canWrite ? review?.own : undefined}
        changeLink={changeLink}
        canEdit={canEditHere}
        canFix={false}
        pin={canShowEntryPin ? recordPin.controls : undefined}
        canSeeProposed={
          resolved.mode === "entry" && Boolean(resolved.entry.proposed)
        }
        entryActions={
          canEditHere &&
          !contributor &&
          currentEntry &&
          !currentEntry.removed &&
          !currentEntry.proposed
            ? [{ id: "/remove", label: t("web.library.client.removeEntry") }]
            : undefined
        }
        activity={false}
        empty={isEmpty && !editor}
        onConnectTool={
          agents
            ? () => {
                router.push(
                  connectToolAddress(agents, scene.namespace, scene.spaceId),
                );
              }
            : undefined
        }
        ruleUse={0}
        entryEditDock={
          resolved.mode === "entry" &&
          !olderVersion &&
          !resolved.entry.removed &&
          !resolved.entry.proposed &&
          !editor &&
          !query
        }
        spacePageLayout
        spaceBanner={spaceBanner}
        pageNotice={hasPageNotice}
        entryEditor={
          editor ? (
            inlineConfirmation ? (
              confirmation
            ) : (
              <EntryEditorPage
                {...scene}
                webBase={webBase}
                phone={phone}
                formId={formId}
                spaceName={spaceName}
                namesFolder={editor.namesFolder}
                // The phone editor covers the page's own banners.
                spaceBanner={
                  phone ? (
                    <>
                      {offlineRetry && <OfflineNotice onRetry={offlineRetry} />}
                      {spaceBanner}
                    </>
                  ) : undefined
                }
                base={editor.base}
                draft={editor.draft}
                // A stale tree holds this entry at its old folder, taking that path.
                entries={availableEntries.filter(
                  ({ id }) => id !== editor.recordId,
                )}
                folders={folderOptions}
                creating={editor.creating}
                canSetReviewDate={false}
                canMarkRule={false}
                impact={impact}
                today={today}
                conflict={
                  conflict && {
                    latest: latestParts(conflict),
                    who: conflict.who,
                    date: conflict.date,
                  }
                }
                onResolveConflict={(keep) => {
                  setEditor((current) => {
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
                    };
                  });
                }}
                onUpdate={(draft) => {
                  setEditor((current) =>
                    current ? { ...current, draft } : current,
                  );
                }}
                folderOf={(id) => folderByEntryId.get(id) ?? rootName}
                entryHref={(id) => entryUrlById.get(id)}
                entryLinks={entryLinks}
                actions={
                  editorActionsProps && (
                    <EntryEditorActions {...editorActionsProps} />
                  )
                }
                overlay={phone ? confirmationPresence : undefined}
                onBack={() =>
                  editorActionsProps?.onClose(
                    hasDraftChanges(editor.draft, editor.base),
                  )
                }
                onDialog={(nextDialog) => {
                  if (
                    nextDialog === "discard" &&
                    !hasDraftChanges(editor.draft, editor.base)
                  ) {
                    setEditor(undefined);
                    return;
                  }
                  setDialog(nextDialog);
                }}
              />
            )
          ) : undefined
        }
        entryHistory={
          resolved.mode === "history" && entryHref ? (
            <>
              {inlineConfirmation && confirmation}
              <EntryHistory
                {...scene}
                webBase={webBase}
                entry={resolved.entry}
                versions={resolved.versions}
                selected={resolved.selected}
                phone={phone}
                canRestore={canWrite}
                asProposal={contributor}
                canErase={false}
                canVoid={() => false}
                disabled={!canWrite || inlineConfirmation}
                entryLinks={entryLinks}
                onSelect={(version) => {
                  const base = `${entryHref}/history`;
                  navigate(
                    version === resolved.currentVersion
                      ? base
                      : `${base}?r=${String(version)}`,
                  );
                }}
                onBack={() => {
                  navigate(entryHref);
                }}
                onDialog={setDialog}
              />
              {historyActions && (
                <EntryHistoryActions
                  {...historyActions}
                  phone
                  asProposal={contributor}
                  disabled={!canWrite}
                  onDialog={setDialog}
                />
              )}
            </>
          ) : undefined
        }
        onLocation={handleLocation}
        onQuery={setQuery}
        onAction={handleAction}
        onReview={openReview}
        onHealth={() => {}}
        onFix={() => {}}
      />
      {focusNode &&
        (phone ? (
          focusNode
        ) : (
          <Drawer
            side="end"
            open
            onOpenChange={(open) => {
              if (!open && entryHref) navigate(entryHref);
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
                    if (entryHref) navigate(entryHref);
                  }}
                />
              </header>
              <div className={css.focusBody}>
                <OutcomeLine outcome={focusOutcome} />
                {focusNode}
              </div>
            </DrawerContent>
          </Drawer>
        ))}
      {!(phone && editor) && confirmationPresence}
      {recordPin.toaster}
    </>
  );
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
