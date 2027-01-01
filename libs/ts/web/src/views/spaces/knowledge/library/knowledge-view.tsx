"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import {
  knowledgeSearchCharacters,
  type KnowledgeSearchHit,
} from "../../../../api/knowledge-search";
import { isReleased } from "../../../../capabilities";
import { copyText } from "../../../../shell/copy-text";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { routePath } from "../../../../routes";
import {
  FrameWebBase,
  PhoneWorkspaceAction,
} from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { Button } from "@lorebay/ui/button";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link2, MessageSquare, Search } from "lucide-react";
import { Link } from "@lorebay/ui/link";
import { useTrailMotion, type TrailItem } from "@lorebay/ui/column";
import { Cover } from "@lorebay/ui/cover";
import { readerPin, type RecordPinControls } from "@lorebay/ui/pin-button";
import { EntryMenu } from "@lorebay/ui/reading";
import { SpacePageLoading } from "@lorebay/ui/space-list";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { PathBar, Spine } from "@lorebay/ui/spine";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  useContext,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  CommentsPanel,
  commentCount,
  commentLauncher,
  type RecordComments,
} from "../../comments/comments-panel";
import {
  OverlayPresence,
  type OverlayLifecycle,
} from "../../../../shell/overlay-presence";
import {
  PersonalContextPanel,
  type PersonalContextProps,
} from "../personal-context/personal-context-panel";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice, PageListState } from "../../../../shell/state-view";
import { ReadFigures, RulesLimit } from "./folder-pane";
import { KnowledgeColumn } from "./knowledge-column";
import {
  KnowledgeFolderMenu,
  KnowledgeHeader,
  KnowledgeMenu,
} from "./knowledge-header";
import {
  KnowledgeReading,
  hasEntryLinks,
  type ChangeLink,
  type WaitingEntryActor,
} from "./knowledge-reading";
import { KnowledgeResults, type KnowledgeSearch } from "./knowledge-results";
import { KnowledgeWaiting } from "./knowledge-waiting";
import {
  countsFor,
  entriesIn,
  entryAddress,
  entryCount,
  knowledgeHref,
  levelsAt,
  syntheticRulesFolderId,
  totalReads,
  type Entry,
  type Folder,
  type Location,
  type Waiting,
} from "./model";
import styles from "./knowledge-view.module.css";

export type KnowledgeFocusRequest = {
  spaceId?: string;
  path?: string;
  entryId?: string;
  id?: string;
};

export type KnowledgeFocusStore = {
  read: () => KnowledgeFocusRequest | undefined;
  write: (request: KnowledgeFocusRequest | undefined) => void;
};

export interface KnowledgeViewProps extends SceneNavigation {
  root: Folder;
  location: Location;
  query: string;
  /** What the typed query found; without it, typing leaves the page as it is. */
  search?: KnowledgeSearch;
  phone: boolean;
  canReview: boolean;
  /** The review sheet, shown in place of the folder under the same header. */
  review?: React.ReactNode;
  canEdit: boolean;
  canFix: boolean;
  canSeeProposed?: boolean;
  activity?: boolean;
  edge?: string;
  empty?: boolean;
  /** Set when the reader has no connected tool that can write in an empty space. */
  onConnectTool?: () => void;
  ruleUse?: number;
  ruleLimitAttempt?: { required: number; remaining: number };
  rulesLimitSetBy?: string;
  asOf?: string;
  spaceName?: string;
  waiting?: Waiting;
  /** Entry-scoped proposer for the open entry's waiting band. */
  waitingActor?: WaitingEntryActor;
  /** Pending changes from the reader or their agents, told on the first page. */
  own?: { waiting: number; redo: number };
  /** Where the open entry's waiting line leads this reader. */
  changeLink?: ChangeLink;
  /** Opens the editor with a browser-saved draft for the current entry. */
  onResumeDraft?: () => void;
  /** Shown beside attachments when opening an attachment fails (for example offline). */
  attachmentError?: string;
  /** The open entry's latest version number, which is also how many History lists. */
  versionCount?: number;
  entryComments?: { entryId: string; record: RecordComments };
  entryActions?: readonly { id: string; label: string; disabled?: boolean }[];
  role?: "owner" | "admin" | "contributor" | "viewer" | null;
  liveEntry?: boolean;
  markPending?: boolean;
  onMarkUpToDate?: (entry: Entry) => void;
  onReviewDate?: (entry: Entry) => void;
  onNotMeMark?: (entry: Entry, mark: string) => void;
  notMeDisabled?: boolean;
  pin?: RecordPinControls;
  readOnlyNotice?: React.ReactNode;
  spaceBanner?: React.ReactNode;
  /** Whether the page shows one of its own notices (receipt, copy result, older version). */
  limitLineEnd?: React.ReactNode;
  /** Offered on the landing page, closed. Nothing here may tell whether the reader has any. */
  personalContext?: PersonalContextProps;
  onBackToSpaces?: () => void;
  entryEditor?: React.ReactNode;
  creatingEntry?: boolean;
  /** The edited entry's name, where the address is not that entry's. */
  entryEditorName?: string;
  entryHistory?: React.ReactNode;
  spacePageLayout?: boolean;
  provenanceOpen?: boolean;
  focusStore?: KnowledgeFocusStore;
  onLocation: (location: Location) => void;
  onRetry?: () => void;
  onQuery: (query: string) => void;
  onAction: (href: string) => void;
  onReview: (entry?: Entry) => void;
  onHealth?: () => void;
  healthSummary?: { show: boolean; count?: number };
  onFix: (entry: Entry) => void;
}

function ownSentence(
  t: Translate,
  { waiting, redo }: { waiting: number; redo: number },
) {
  if (redo) return t("web.library.view.ownRedo", { count: redo });
  return t("web.library.view.ownWaiting", { count: waiting });
}

function retryKnowledge() {
  window.location.reload();
}

export function KnowledgeView(props: KnowledgeViewProps) {
  const frameBase = useContext(FrameWebBase);
  const { namespace, spaceId, spaceSlug, navigation } = props;
  const webBase = props.webBase ?? frameBase;
  if (!routeIsVisible(navigation, "knowledge"))
    return (
      <AddressStateView
        state="unknown"
        phone={props.phone}
        onBack={props.onBackToSpaces}
      />
    );
  const baseHref =
    namespace && spaceId && spaceSlug && navigation.namespace === namespace
      ? allowedRouteHref(
          webBase,
          navigation,
          routePath("knowledge", { namespace, space: spaceSlug }),
          "knowledge",
          { spaceId },
        )
      : undefined;
  if (!baseHref && props.edge === "busy")
    return (
      <SpacePageLoading
        page="knowledge-entry"
        release={1}
        phone={props.phone}
      />
    );
  if (!baseHref && props.edge === "offline")
    return (
      <AddressStateView
        state="offline"
        phone={props.phone}
        onRetry={props.onRetry ?? retryKnowledge}
      />
    );
  if (!baseHref)
    return (
      <AddressStateView
        state="unknown"
        phone={props.phone}
        onBack={props.onBackToSpaces}
      />
    );
  return (
    <KnowledgeLibrary
      key={sceneScopeKey(props)}
      {...props}
      webBase={webBase}
      baseHref={baseHref}
    />
  );
}

function KnowledgeLibrary(
  props: KnowledgeViewProps & { baseHref: string; webBase: string },
) {
  const t = useTranslations();
  const format = useFormats();
  const {
    root,
    location,
    query,
    phone,
    navigation,
    spaceId,
    webBase,
    canReview,
    canEdit,
    canFix,
    canSeeProposed = canReview,
    waiting,
    own,
    edge,
    asOf,
    baseHref,
    spaceName,
    onLocation,
    onRetry = retryKnowledge,
    onQuery,
    onAction,
    onHealth,
    healthSummary,
    onReview,
    onFix,
    activity = true,
  } = props;
  const searchable = isReleased("knowledge_search", navigation.released);
  const shownQuery = searchable ? query : "";
  const order = location.order ?? "name";
  const all = entriesIn(root);
  const addressLevels = levelsAt(root, location.path);
  const addressFolder = addressLevels.at(-1) ?? root;
  const entry = addressFolder.entries.find(
    ({ id, proposed }) =>
      id === location.entryId && (!proposed || canSeeProposed),
  );
  const requestedTrail = location.trail && levelsAt(root, location.trail);
  const useTrail = requestedTrail
    ?.at(-1)
    ?.entries.some(({ id }) => id === entry?.id);
  const path = useTrail && location.trail ? location.trail : location.path;
  const levels = useTrail && requestedTrail ? requestedTrail : addressLevels;
  const at = levels.at(-1) ?? root;
  const busy = edge === "busy";
  const loadError = edge === "load-error";
  const listBlocked = busy || loadError;
  const invalidAddress =
    !listBlocked &&
    (edge === "error" ||
      edge === "forbidden" ||
      addressLevels.length !== location.path.length + 1 ||
      Boolean(location.entryId && !entry));
  const canWrite =
    navigation.permissions?.has("write_content") === true && !edge;
  const canOpenComments = isReleased("comments", navigation.released);
  const pendingReview =
    !listBlocked && canReview && canWrite ? waiting : undefined;
  // An editor opened during a search takes the results' place.
  const search =
    shownQuery.trim() && !props.entryEditor ? props.search : undefined;
  const searching = Boolean(search);
  const inFolder = addressLevels.length > 1;
  const searchCut =
    searching && Array.from(shownQuery).length >= knowledgeSearchCharacters;
  const searchCutText = searchCut
    ? t("web.library.view.searchCut", { limit: knowledgeSearchCharacters })
    : "";
  const reviewParams = new URLSearchParams({ view: "review" });
  if (path.length && !entry && pendingReview?.request)
    reviewParams.set("request", pendingReview.request);
  const reviewHref = `${baseHref}?${reviewParams}`;
  const personalContext =
    isReleased("space_pages", navigation.released) &&
    !listBlocked &&
    !invalidAddress &&
    !searching &&
    !path.length &&
    !entry &&
    !props.entryEditor &&
    !props.entryHistory
      ? props.personalContext
      : undefined;
  const myAgentsHref = allowedRouteHref(
    webBase,
    navigation,
    routePath("my_agents"),
    "my_agents",
    { selectNamespace: true },
  );
  const contextLauncher = useRef<HTMLButtonElement>(null);
  const [contextOpenings, setContextOpenings] = useState(0);
  const [contextOpening, setContextOpening] = useState<{
    id: number;
    sessionKey: string;
  }>();
  if (
    contextOpening &&
    contextOpening.sessionKey !== personalContext?.sessionKey
  )
    setContextOpening(undefined);
  const pageRef = useRef<HTMLElement>(null);
  const trailRef = useRef<HTMLDivElement>(null);
  const [phoneSearch, setPhoneSearch] = useState<string>();
  const coverSearch = phone && (path.length > 0 || Boolean(entry));
  const coverShown =
    coverSearch && !listBlocked && !props.empty && !props.entryEditor;
  const phoneSearchOpen =
    coverShown &&
    (phoneSearch === path.join("/") || Boolean(shownQuery.trim()));

  function closePhoneSearch() {
    onQuery("");
    setPhoneSearch(undefined);
    requestAnimationFrame(() => {
      pageRef.current
        ?.querySelector<HTMLElement>(
          "[data-entry-menu], [data-folder-menu], [data-cover-search]",
        )
        ?.focus();
    });
  }
  const localFocus = useRef<KnowledgeFocusRequest | undefined>(undefined);
  const { focusStore } = props;
  const readFocus = () => (focusStore ? focusStore.read() : localFocus.current);
  const writeFocus = (request: KnowledgeFocusRequest | undefined) => {
    if (focusStore) focusStore.write(request);
    else localFocus.current = request;
  };
  const [opened, setOpened] = useState(0);
  const [manualCopy, setManualCopy] = useState<string>();
  const [copyStatus, setCopyStatus] = useState("");
  function addressHref(
    targetPath: readonly string[],
    targetLevels: typeof addressLevels,
    record?: Entry,
  ) {
    const rulesFolder =
      !record &&
      targetPath.length === 1 &&
      targetPath[0] === syntheticRulesFolderId;
    return allowedRouteHref(
      webBase,
      navigation,
      rulesFolder
        ? `${baseHref}?view=rules`
        : knowledgeHref(baseHref, targetLevels, record),
      "knowledge",
      { spaceId },
    );
  }
  const currentPath = addressHref(location.path, addressLevels, entry);
  function withSearch(address: URL) {
    if (searching) address.searchParams.set("q", shownQuery);
    return address;
  }
  const currentAddress =
    currentPath &&
    withSearch(new URL(currentPath, "https://lorebay.example.com"));
  const copiedAddress = manualCopy && new URL(manualCopy);
  function copyLink() {
    if (!currentPath) return;
    const href = withSearch(new URL(currentPath, window.location.origin)).href;
    void copyText(href).then(
      () => {
        setManualCopy(undefined);
        setCopyStatus(t("web.library.view.linkCopied"));
      },
      () => {
        setManualCopy(href);
        setCopyStatus(t("web.library.view.copyLinkManually"));
      },
    );
  }
  function runAction(action: string) {
    if (action === "/copy-link") {
      if (entry && currentPath) onAction(action);
      else if (!entry) copyLink();
    } else if (
      (action !== "/edit" &&
        action !== "/new-folder" &&
        action !== "/new-entry") ||
      (canWrite && canEdit)
    )
      onAction(action);
  }
  const pathKey = path.join("/");
  const prepareMotion = useTrailMotion(trailRef, pathKey);

  function focusRow() {
    const request = readFocus();
    if (!request) return;
    if (request.spaceId !== undefined && request.spaceId !== spaceId) {
      writeFocus(undefined);
      return;
    }
    if (request.path !== undefined && request.path !== pathKey) return;
    if (request.entryId !== undefined && request.entryId !== location.entryId)
      return;
    writeFocus(undefined);
    const trail = trailRef.current;
    if (!trail) return;
    const current = trail.querySelector<HTMLElement>("[data-column]");
    if (!current && phone) {
      trail
        .querySelector<HTMLElement>("[data-slot='knowledge-cover'] h2")
        ?.focus();
      return;
    }
    const rows = Array.from(
      current?.querySelectorAll<HTMLElement>(
        "a[data-trail-row], button[data-trail-row]",
      ) ?? [],
    );
    (
      rows.find(({ dataset }) => dataset.rowId === request.id) ??
      rows[0] ??
      current ??
      trail
    ).focus();
  }

  const syncFocus = useEffectEvent(() => {
    focusRow();
  });

  useLayoutEffect(() => {
    syncFocus();
  }, [pathKey, location.entryId, searching, spaceId, phone]);

  const availableEntries = new Set(
    all
      .filter(({ removed, proposed }) => !removed && !proposed)
      .map(({ id }) => id),
  );
  const counts = countsFor(root, canReview, activity, asOf, availableEntries);
  function onEntry(id: string, keyboard = true) {
    const address = entryAddress(root, id);
    if (address) {
      if (id === location.entryId) setOpened((count) => count + 1);
      if (!keyboard) {
        writeFocus(undefined);
      } else if (id !== location.entryId || query) {
        writeFocus({
          spaceId,
          path: (at.entries.find((item) => item.id === id)?.canonicalPath
            ? path
            : address.path
          ).join("/"),
          entryId: id,
          id,
        });
      }
      // Another address drops the search; this one keeps it in the entry's history.
      if (query && id === location.entryId) onQuery("");
      const projected = at.entries.find(
        (item) => item.id === id,
      )?.canonicalPath;
      onLocation(projected ? { ...address, trail: path } : address);
    }
  }

  function openHit(hit: KnowledgeSearchHit, href: string, keyboard: boolean) {
    const address = entryAddress(root, hit.id);
    const known = all.find(({ id }) => id === hit.id);
    if (
      address &&
      knowledgeHref(baseHref, levelsAt(root, address.path), known) === href
    ) {
      onEntry(hit.id, keyboard);
      return;
    }
    // Written or moved since the page was read, so only the hit's address leads to it.
    onLocation({
      path: hit.path.split("/").slice(0, -1),
      entryId: hit.id,
      entryHref: href,
    });
  }

  function step(depth: number, keyboard = false) {
    const nextPath = path.slice(0, depth);
    writeFocus(
      keyboard
        ? {
            spaceId,
            path: nextPath.join("/"),
            id: depth < path.length ? path[depth] : entry?.id,
          }
        : undefined,
    );
    if (depth !== path.length && !phone) prepareMotion(-1, keyboard);
    onLocation({
      path: nextPath,
      order: depth === path.length ? order : undefined,
    });
  }

  const columnOptions = {
    canReview,
    canSeeProposed,
    activity,
    asOf,
    availableEntries,
  };
  const limit = at.id === syntheticRulesFolderId && (
    <RulesLimit
      count={entryCount(at)}
      percent={props.ruleUse}
      attempt={props.ruleLimitAttempt}
      setBy={props.rulesLimitSetBy ?? t("brand")}
      phone={phone}
      end={props.limitLineEnd}
    />
  );
  const names = levels.slice(1).map(({ name }) => name);
  const fullPath = names.join(" › ");
  const shortPath =
    names.length > 2 ? [names[0], "…", names.at(-1)].join(" › ") : undefined;
  const [openCommentRecord, setOpenCommentRecord] = useState<string>();
  const [dismissedCommentLink, setDismissedCommentLink] = useState<string>();
  const [phoneSection, setPhoneSection] = useState<{
    entryId: string;
    section: "links" | "details";
  }>();
  const commentRecord =
    canOpenComments &&
    !listBlocked &&
    !invalidAddress &&
    entry &&
    !entry.removed &&
    !searching &&
    !props.entryHistory &&
    !props.entryEditor &&
    props.entryComments?.entryId === entry.id
      ? {
          ...props.entryComments.record,
          onSend: canWrite ? props.entryComments.record.onSend : undefined,
          onEdit: canWrite ? props.entryComments.record.onEdit : undefined,
          onDelete: canWrite ? props.entryComments.record.onDelete : undefined,
          readOnlyReason:
            !canWrite && edge !== "offline"
              ? (props.entryComments.record.readOnlyReason ??
                (edge === "readonly" ? t("web.library.view.readOnly") : ""))
              : props.entryComments.record.readOnlyReason,
          onRemoveText:
            edge !== "offline"
              ? props.entryComments.record.onRemoveText
              : undefined,
        }
      : undefined;
  const linkedComment = commentRecord?.linkedCommentId;
  const linkKey = linkedComment && `${commentRecord.recordId}:${linkedComment}`;
  const commentsOpen = Boolean(
    commentRecord &&
    (openCommentRecord === commentRecord.recordId ||
      (linkKey && dismissedCommentLink !== linkKey)),
  );
  const commentAction = "/comments";
  const hasPhoneSearch = coverShown && searchable;
  const entryActions = [
    ...(hasPhoneSearch
      ? [{ id: "/search", label: t("web.library.header.searchLabel") }]
      : []),
    ...(commentRecord && phone
      ? [{ id: commentAction, label: commentLauncher(t, commentRecord) }]
      : []),
    ...(phone && entry && !entry.proposed && !entry.removed
      ? [
          ...(hasEntryLinks(entry, all, format.compare) || entry.brokenLinkCount
            ? [{ id: "/phone-links", label: t("web.library.reading.links") }]
            : []),
          ...(entry.agentReads && entry.agentReads.tasks > 0
            ? [
                {
                  id: "/phone-used-by",
                  label: t("web.library.reading.usedByTasks", {
                    count: entry.agentReads.tasks,
                    formatted: format.number(entry.agentReads.tasks),
                  }),
                },
              ]
            : []),
          { id: "/history", label: t("web.library.history.versionsTitle") },
          { id: "/phone-details", label: t("web.library.history.details") },
        ]
      : []),
    ...(props.entryActions ?? []).filter(({ id }) => id !== commentAction),
  ];
  const visibleComments = commentRecord && commentCount(commentRecord);
  const pin =
    isReleased("pins", navigation.released) && !invalidAddress
      ? readerPin(props.pin, canWrite)
      : undefined;

  function focusEntryMenu() {
    return pageRef.current?.querySelector<HTMLButtonElement>(
      "button[data-entry-menu]",
    );
  }

  function closeComments() {
    setOpenCommentRecord(undefined);
    setDismissedCommentLink(linkKey);
    if (!phone)
      requestAnimationFrame(() =>
        focusEntryMenu()?.focus({ preventScroll: true }),
      );
  }

  function handleEntryAction(action: string) {
    if (action === "/search") {
      setPhoneSearch(pathKey);
      return;
    }
    if (action === "/phone-links" && entry) {
      setPhoneSection({ entryId: entry.id, section: "links" });
      return;
    }
    if ((action === "/phone-details" || action === "/phone-used-by") && entry) {
      setPhoneSection({ entryId: entry.id, section: "details" });
      return;
    }
    if (action === commentAction && commentRecord) {
      setOpenCommentRecord(commentRecord.recordId);
      return;
    }
    if (commentsOpen) {
      setOpenCommentRecord(undefined);
      setDismissedCommentLink(linkKey);
    }
    runAction(action);
  }

  const shownComments =
    commentsOpen && commentRecord
      ? dismissedCommentLink === linkKey && linkKey
        ? { ...commentRecord, linkedCommentId: undefined }
        : commentRecord
      : undefined;
  const renderComments = (
    record: RecordComments,
    lifecycle?: OverlayLifecycle,
  ) => (
    <CommentsPanel
      {...lifecycle}
      record={record}
      layout="entry"
      phone={phone}
      autoFocus
      onClose={closeComments}
      finalFocus={focusEntryMenu}
    />
  );

  const reading =
    props.entryHistory ??
    (entry && (
      <KnowledgeReading
        hue={at.hue}
        {...{
          entry,
          root,
          all,
          phone,
          activity,
          onEntry,
          onAction,
          onFix,
          waiting,
          waitingActor: props.waitingActor,
          changeLink: props.changeLink,
          onResumeDraft: props.onResumeDraft,
          attachmentError: props.attachmentError,
          versionCount: props.versionCount,
          asOf,
          baseHref,
          destination: { base: webBase, navigation },
          attachments: entry.attachments?.flatMap((file) => {
            const href = allowedRouteHref(
              webBase,
              navigation,
              file.href,
              ["file", "file_link"],
              { spaceId },
            );
            return href ? [{ ...file, href }] : [];
          }),
          spaceName,
          canFix: canFix && canWrite,
          canEdit: canEdit && canWrite,
          canWrite,
          liveEntry: props.liveEntry ?? true,
          role: props.role,
          onMarkUpToDate: props.onMarkUpToDate,
          onReviewDate: props.onReviewDate,
          onNotMeMark: props.onNotMeMark,
          notMeDisabled: props.notMeDisabled,
          markPending: props.markPending,
          provenanceOpen: props.provenanceOpen,
          phoneSection:
            phone && phoneSection?.entryId === entry.id
              ? phoneSection.section
              : undefined,
          onClosePhoneSection: () => {
            setPhoneSection(undefined);
          },
        }}
      />
    ));

  const ancestors = levels.slice(0, -1);
  const parentDepth = ancestors.length - 1;
  const folderCover =
    path.length > 0 &&
    !entry &&
    !props.entryEditor &&
    !searching &&
    !listBlocked &&
    !props.empty;
  const emptyFolder = folderCover && !at.entries.length && !at.folders.length;
  const desktopColumn = !phone && (
    <>
      {ancestors.map((folder, depth) =>
        depth === 0 || depth >= parentDepth - 2 ? (
          <Spine
            key={JSON.stringify(path.slice(0, depth))}
            folder={folder}
            depth={depth}
            edge={depth > 0 && depth < parentDepth}
            onOpen={(keyboard) => {
              step(depth, keyboard);
            }}
          />
        ) : null,
      )}
      {!emptyFolder && (
        <KnowledgeColumn
          key={`${pathKey}:${order}`}
          folder={at}
          depth={path.length}
          {...{ path, opened, limit, order }}
          entry={props.creatingEntry ? undefined : entry}
          rowHref={rowHref}
          options={columnOptions}
          onStep={step}
          onOpen={openColumn}
        />
      )}
    </>
  );
  function openColumn(
    folder: Folder,
    depth: number,
    item: TrailItem,
    keyboard: boolean,
  ) {
    if (!rowHref(folder, depth, item)) return;
    if (item.kind === "folder") {
      const nextPath = [...path.slice(0, depth), item.id];
      writeFocus(keyboard ? { spaceId, path: nextPath.join("/") } : undefined);
      if (path[depth] !== item.id || depth + 1 !== path.length) {
        if (!phone) prepareMotion(1, keyboard);
      } else if (!entry) {
        focusRow();
        if (!props.entryEditor) return;
      }
      onLocation({ path: nextPath });
      return;
    }
    if (
      folder.entries.some(
        ({ id, canonicalPath }) => id === item.id && canonicalPath,
      )
    ) {
      onEntry(item.id, keyboard);
      return;
    }
    writeFocus(
      keyboard
        ? {
            spaceId,
            path: path.slice(0, depth).join("/"),
            entryId: item.id,
            id: item.id,
          }
        : undefined,
    );
    onLocation({
      path: path.slice(0, depth),
      entryId: item.id,
      order: depth === path.length ? order : undefined,
    });
  }

  if (
    canOpenComments &&
    !listBlocked &&
    edge !== "offline" &&
    props.entryComments?.entryId === location.entryId &&
    props.entryComments?.record.unavailableLink
  ) {
    return (
      <AddressStateView
        state="unknown"
        phone={phone}
        onBack={
          props.onBackToSpaces ??
          (() => {
            onLocation({ path: [] });
          })
        }
      />
    );
  }

  if (edge === "offline" && invalidAddress) {
    return <AddressStateView state="offline" phone={phone} onRetry={onRetry} />;
  }
  if (invalidAddress) {
    return (
      <AddressStateView
        state="unknown"
        phone={phone}
        backLabel={t("web.library.view.backToSpaces")}
        onBack={
          props.onBackToSpaces ??
          (() => {
            onAction("/spaces");
          })
        }
      />
    );
  }

  function rowTargetHref(targetPath: readonly string[], record?: Entry) {
    const targetLevels = levelsAt(root, targetPath);
    if (targetLevels.length !== targetPath.length + 1) return;
    if (
      record &&
      !targetLevels
        .at(-1)
        ?.entries.some(
          ({ id, removed, proposed }) =>
            id === record.id && !removed && (!proposed || canSeeProposed),
        )
    )
      return;
    return addressHref(targetPath, targetLevels, record);
  }

  function rowHref(folder: Folder, depth: number, item: TrailItem) {
    const parentPath = path.slice(0, depth);
    if (item.kind === "folder") return rowTargetHref([...parentPath, item.id]);
    const record = folder.entries.find(({ id }) => id === item.id);
    return record && rowTargetHref(record.canonicalPath ?? parentPath, record);
  }

  const banner = edge === "readonly" && props.readOnlyNotice;
  const canCreate = canEdit && canWrite;
  const hasReadFigures =
    !phone &&
    !entry &&
    !listBlocked &&
    !searching &&
    !emptyFolder &&
    activity &&
    entriesIn(at).some(
      (record) => !record.proposed && !record.removed && totalReads(record) > 0,
    );
  const folderEmptyState = emptyFolder ? (
    <div className={styles.paneEmpty}>
      <PageListState
        title={t("web.library.view.emptyFolder")}
        line={t("web.library.view.emptyLine")}
        actionContent={
          canCreate ? (
            <Button
              variant={pendingReview ? "secondary" : "primary"}
              size={phone ? "touch" : "lg"}
              onClick={() => {
                runAction("/new-entry");
              }}
            >
              {t("web.library.view.newEntry")}
            </Button>
          ) : undefined
        }
      />
    </div>
  ) : undefined;
  const newEntryInPage = props.empty && !searching && !props.onConnectTool;
  const canCreateFromMenu = canCreate && !newEntryInPage;
  const newFolder = () => {
    runAction("/new-folder");
  };
  const libraryMenu = (
    <KnowledgeMenu
      {...{ phone, order, onHealth, activity }}
      folder={path.length > 0}
      onCover={phone && folderCover}
      canEdit={canCreateFromMenu}
      canReview={canReview && canWrite && !props.review}
      onAction={runAction}
      onNewFolder={
        canCreateFromMenu && (phone || !folderCover) ? newFolder : undefined
      }
      onSearch={
        folderCover && hasPhoneSearch
          ? () => {
              setPhoneSearch(pathKey);
            }
          : undefined
      }
      contextLauncherRef={contextLauncher}
      onContext={
        personalContext &&
        (() => {
          setContextOpenings(contextOpenings + 1);
          setContextOpening({
            id: contextOpenings,
            sessionKey: personalContext.sessionKey,
          });
        })
      }
      onOrder={(next) => {
        onLocation({ ...location, order: next });
      }}
      healthSummary={
        !listBlocked && !props.empty && !path.length && !entry
          ? (healthSummary ??
            (activity
              ? { show: counts.fix > 0, count: counts.fix }
              : undefined))
          : undefined
      }
      onReview={onReview}
    />
  );
  const header =
    (coverShown || (props.review && (phone || props.empty))) &&
    !phoneSearchOpen ? (
      <VisuallyHidden render={<h1 />}>
        {t("web.library.header.title")}
      </VisuallyHidden>
    ) : (
      <KnowledgeHeader
        key={pathKey}
        {...{ phone, onQuery }}
        newEntryInPage={newEntryInPage || emptyFolder}
        searchable={searchable}
        onAction={runAction}
        query={shownQuery}
        blocked={listBlocked}
        empty={props.empty}
        canEdit={canCreate}
        menu={
          coverShown ? undefined : phone && !coverSearch ? (
            <PhoneWorkspaceAction>{libraryMenu}</PhoneWorkspaceAction>
          ) : (
            libraryMenu
          )
        }
        onCloseSearch={phoneSearchOpen ? closePhoneSearch : undefined}
      />
    );
  return (
    <article
      ref={pageRef}
      className={styles.page}
      data-phone={phone || undefined}
      data-phone-content-scroll={phone || undefined}
      data-phone-header={coverSearch || undefined}
      data-knowledge-view=""
      data-space-page={props.spacePageLayout || undefined}
      data-page-column="library"
      data-entry-workflow={
        props.entryEditor ? "edit" : props.entryHistory ? "history" : undefined
      }
    >
      <VisuallyHidden role="status">{copyStatus}</VisuallyHidden>
      <VisuallyHidden role="status">{searchCutText}</VisuallyHidden>
      {manualCopy &&
        copiedAddress &&
        currentAddress &&
        copiedAddress.pathname === currentAddress.pathname &&
        copiedAddress.search === currentAddress.search && (
          <ManualCopy
            value={manualCopy}
            label={t("web.library.view.linkLabel")}
          />
        )}
      {banner ? (
        <div className={styles.headerWithBanner}>
          {banner}
          {header}
        </div>
      ) : (
        header
      )}
      {!loadError && !busy && props.spaceBanner}
      {edge === "readonly" && !props.readOnlyNotice && !props.entryEditor && (
        <p className={styles.notice} role="status">
          {t("web.library.view.readOnly")}
        </p>
      )}
      {edge === "offline" ? (
        <OfflineNotice onRetry={onRetry}>
          {t("web.library.view.offline")}
        </OfflineNotice>
      ) : (
        // A phone's editor covers the page and draws the notice itself.
        !(phone && props.entryEditor) && <FrameOfflineNotice />
      )}
      {pendingReview &&
        !props.review &&
        !searching &&
        !props.entryEditor &&
        !entry &&
        ((phone && path.length === 0) || props.empty) && (
          <KnowledgeWaiting
            waiting={pendingReview}
            phone={phone}
            href={reviewHref}
            onOpen={() => {
              onReview();
            }}
          />
        )}
      {own &&
        !props.review &&
        canWrite &&
        !listBlocked &&
        !searching &&
        !path.length &&
        !entry &&
        !props.entryEditor && (
          <p className={styles.notice}>
            <Link
              variant="prose"
              href={reviewHref}
              onClick={(event) => {
                followRouteLink(event, reviewHref, () => {
                  onReview();
                });
              }}
            >
              {ownSentence(t, own)}
            </Link>
          </p>
        )}
      {loadError ? (
        <PageListState
          title={t("web.library.view.loadErrorTitle")}
          line={t("web.library.view.loadErrorLine")}
          pose="error"
          action={{ label: t("web.library.view.tryAgain"), onClick: onRetry }}
        />
      ) : busy ? (
        <SpacePageLoading
          page="knowledge-entry"
          release={1}
          phone={phone}
          showTitle={false}
        />
      ) : search ? (
        <KnowledgeResults
          search={search}
          root={root}
          place={
            inFolder
              ? (addressLevels.at(-1)?.name ?? root.name)
              : (spaceName ?? root.name)
          }
          folder={inFolder}
          limit={searchCut ? knowledgeSearchCharacters : undefined}
          baseHref={baseHref}
          phone={phone}
          columnOptions={columnOptions}
          onClear={() => {
            onQuery("");
          }}
          onSearchAll={() => {
            onLocation({
              path: [],
              entryHref: `${baseHref}?${new URLSearchParams({ q: shownQuery }).toString()}`,
            });
          }}
          onOpen={openHit}
        />
      ) : props.review && !props.entryEditor ? (
        props.review
      ) : props.empty ? (
        <PageListState
          title={t("web.library.view.emptyTitle")}
          line={t("web.library.view.emptyLine")}
          actionContent={
            canEdit && canWrite ? (
              <Button
                variant={pendingReview ? "secondary" : "primary"}
                size={phone ? "touch" : "lg"}
                onClick={
                  props.onConnectTool ??
                  (() => {
                    runAction("/new-entry");
                  })
                }
              >
                {props.onConnectTool
                  ? t("web.library.view.connectTool")
                  : t("web.library.view.newEntry")}
              </Button>
            ) : undefined
          }
        />
      ) : props.entryEditor ? (
        <div className={styles.trail} ref={trailRef}>
          {phone ? (
            <PathBar levels={levels} count={entryCount(at)} onStep={step} />
          ) : (
            desktopColumn
          )}
          <div className={styles.pane} data-knowledge-pane="">
            <VisuallyHidden render={<h2 />}>
              {props.creatingEntry
                ? t("web.library.view.newEntry")
                : (props.entryEditorName ??
                  entry?.name ??
                  t("web.library.view.newEntry"))}
            </VisuallyHidden>
            {props.entryEditor}
          </div>
        </div>
      ) : (
        <div className={styles.trail} ref={trailRef}>
          {props.entryHistory && !phone
            ? levels.map((level, index) => (
                <Spine
                  key={level.id}
                  folder={level}
                  depth={index}
                  edge={index > 0 && index < levels.length - 1}
                  onOpen={(keyboard) => {
                    step(index, keyboard);
                  }}
                />
              ))
            : desktopColumn}
          <div
            className={styles.pane}
            data-knowledge-pane=""
            data-trail-track="reading"
          >
            {entry ? (
              <>
                {!props.entryHistory && (
                  <Cover
                    title={entry.name}
                    note={
                      phone
                        ? undefined
                        : path.length > 1
                          ? (shortPath ?? fullPath)
                          : undefined
                    }
                    fullNote={shortPath ? fullPath : undefined}
                    hue={at.hue}
                    variant="entry"
                    phoneBack={
                      phone
                        ? {
                            label: at.name,
                            onBack: () => {
                              step(path.length, true);
                            },
                          }
                        : undefined
                    }
                  >
                    {!entry.removed && (
                      <div className={styles.coverTools}>
                        {!phone && canEdit && canWrite && !entry.proposed && (
                          <Button
                            variant="ghost"
                            className={styles.coverEdit}
                            onClick={() => {
                              handleEntryAction("/edit");
                            }}
                          >
                            {t("web.library.view.edit")}
                          </Button>
                        )}
                        {!phone &&
                          commentRecord &&
                          (visibleComments ? (
                            <Button
                              variant="ghost"
                              className={styles.coverComment}
                              leadingIcon={MessageSquare}
                              aria-label={commentLauncher(t, commentRecord)}
                              onClick={() => {
                                handleEntryAction(commentAction);
                              }}
                            >
                              {format.number(visibleComments)}
                            </Button>
                          ) : (
                            <IconButton
                              className={styles.coverIcon}
                              icon={MessageSquare}
                              label={commentLauncher(t, commentRecord)}
                              onClick={() => {
                                handleEntryAction(commentAction);
                              }}
                            />
                          ))}
                        <EntryMenu
                          name={entry.name}
                          proposed={entry.proposed}
                          showHistory={false}
                          activity={activity}
                          canEdit={phone && canEdit && canWrite}
                          disabled={!canWrite}
                          actions={entryActions}
                          pin={pin}
                          phone={phone}
                          onAction={handleEntryAction}
                          cover
                        />
                      </div>
                    )}
                    {entry.removed && (
                      <div className={styles.coverTools}>
                        {props.entryActions?.length ? (
                          <EntryMenu
                            name={entry.name}
                            showHistory={false}
                            activity={false}
                            canEdit={false}
                            actions={props.entryActions}
                            phone={phone}
                            onAction={handleEntryAction}
                            cover
                          />
                        ) : (
                          <IconButton
                            className={styles.coverIcon}
                            size={phone ? "touch" : "md"}
                            icon={Link2}
                            label={t("web.library.header.copyLink")}
                            onClick={() => {
                              handleEntryAction("/copy-link");
                            }}
                          />
                        )}
                        {hasPhoneSearch && (
                          <IconButton
                            data-cover-search=""
                            className={styles.coverIcon}
                            size="touch"
                            icon={Search}
                            label={t("web.library.header.searchLabel")}
                            onClick={() => {
                              setPhoneSearch(pathKey);
                            }}
                          />
                        )}
                      </div>
                    )}
                  </Cover>
                )}
                {reading}
              </>
            ) : (
              <>
                {(!phone || path.length > 0) && (
                  <Cover
                    title={
                      path.length ? at.name : t("web.library.view.everything")
                    }
                    hue={at.hue}
                    variant="entry"
                    phoneBack={
                      phone
                        ? {
                            label: levels.at(-2)?.name ?? root.name,
                            onBack: () => {
                              step(path.length - 1, true);
                            },
                          }
                        : undefined
                    }
                  >
                    {folderCover &&
                      (phone
                        ? libraryMenu
                        : canCreateFromMenu && (
                            <KnowledgeFolderMenu
                              name={at.name}
                              onNewFolder={newFolder}
                            />
                          ))}
                  </Cover>
                )}
                {phone ? (
                  <>
                    {path.length > 0 && pendingReview && (
                      <KnowledgeWaiting
                        waiting={pendingReview}
                        phone
                        href={reviewHref}
                        onOpen={onReview}
                      />
                    )}
                    {folderEmptyState ?? (
                      <KnowledgeColumn
                        key={`${pathKey}:${order}`}
                        folder={at}
                        depth={path.length}
                        {...{ path, limit, order }}
                        rowHref={rowHref}
                        options={columnOptions}
                        phone
                        onStep={step}
                        onOpen={openColumn}
                      />
                    )}
                  </>
                ) : (
                  <div className={styles.paneContent}>
                    {pendingReview && (
                      <KnowledgeWaiting
                        waiting={pendingReview}
                        phone={false}
                        href={reviewHref}
                        onOpen={() => {
                          onReview();
                        }}
                      />
                    )}
                    {folderEmptyState ??
                      (hasReadFigures ? (
                        <ReadFigures
                          folder={at}
                          home={path.length === 0}
                          asOf={asOf}
                          onEntry={onEntry}
                        />
                      ) : (
                        <div className={styles.paneEmpty}>
                          <PageListState
                            title={
                              activity
                                ? t("web.library.view.noReadsTitle")
                                : t("web.library.view.browseTitle")
                            }
                            line={
                              activity
                                ? t("web.library.view.noReadsLine")
                                : t("web.library.view.browseLine")
                            }
                          />
                        </div>
                      ))}
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      )}
      <OverlayPresence
        selection={shownComments}
        selectionKey={
          shownComments
            ? viewStateKey(shownComments.namespaceId, shownComments.recordId)
            : undefined
        }
        canShow={(record) =>
          record.namespaceId === commentRecord?.namespaceId &&
          record.recordId === commentRecord.recordId
        }
      >
        {(record, lifecycle) =>
          commentRecord &&
          renderComments(
            { ...commentRecord, linkedCommentId: record.linkedCommentId },
            lifecycle,
          )
        }
      </OverlayPresence>
      <OverlayPresence
        selection={contextOpening}
        selectionKey={contextOpening && String(contextOpening.id)}
        canShow={({ sessionKey }) => sessionKey === personalContext?.sessionKey}
      >
        {(_, lifecycle) =>
          personalContext && (
            <PersonalContextPanel
              {...personalContext}
              myAgentsHref={myAgentsHref}
              lifecycle={lifecycle}
              returnFocus={contextLauncher}
              onNavigate={navigation.onNavigate}
              onClose={() => {
                setContextOpening(undefined);
              }}
            />
          )
        }
      </OverlayPresence>
    </article>
  );
}
