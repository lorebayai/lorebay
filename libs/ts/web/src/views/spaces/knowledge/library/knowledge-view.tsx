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
  PhoneWorkspaceFooter,
  useAppFrameCompact,
  usePhoneWorkspaceFooterReady,
} from "../../../../shell/app-frame";
import { scrollContainer } from "../../../../shell/list-motion";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { DailyBars } from "@lorebay/ui/cover-numbers";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import { useTrailMotion, type TrailItem } from "@lorebay/ui/column";
import { Cover } from "@lorebay/ui/cover";
import { readerPin, type RecordPinControls } from "@lorebay/ui/pin-button";
import { EntryMenu } from "@lorebay/ui/reading";
import { Dock, SpacePageLoading } from "@lorebay/ui/space-list";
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
import { ReadMost, RulesLimit } from "./folder-pane";
import { KnowledgeColumn } from "./knowledge-column";
import { KnowledgeHeader } from "./knowledge-header";
import { KnowledgeReading, type ChangeLink } from "./knowledge-reading";
import { KnowledgeResults, type KnowledgeSearch } from "./knowledge-results";
import { KnowledgeWaiting } from "./knowledge-waiting";
import {
  countsFor,
  entriesIn,
  entryAddress,
  entryCount,
  folderNumbers,
  knowledgeHref,
  levelsAt,
  syntheticRulesFolderId,
  type Entry,
  type Folder,
  type Location,
  type Waiting,
} from "./model";
import styles from "./knowledge-view.module.css";

const readingMinWidth = 410;

export type KnowledgeFocusRequest = {
  spaceId?: string;
  path?: string;
  entryId?: string;
  id?: string;
  column?: string;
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
  /** Pending changes from the reader or their agents, told on the first page. */
  own?: { waiting: number; redo: number };
  /** Where the open entry's waiting line leads this reader. */
  changeLink?: ChangeLink;
  entryComments?: { entryId: string; record: RecordComments };
  entryActions?: readonly { id: string; label: string; disabled?: boolean }[];
  pin?: RecordPinControls;
  readOnlyNotice?: React.ReactNode;
  spaceBanner?: React.ReactNode;
  /** Whether the page shows one of its own notices (receipt, copy result, older version). */
  pageNotice?: boolean;
  limitLineEnd?: React.ReactNode;
  /** Offered on the landing page, closed. Nothing here may tell whether the reader has any. */
  personalContext?: PersonalContextProps;
  onBackToSpaces?: () => void;
  entryEditor?: React.ReactNode;
  entryHistory?: React.ReactNode;
  entryEditDock?: boolean;
  spacePageLayout?: boolean;
  provenanceOpen?: boolean;
  focusStore?: KnowledgeFocusStore;
  onLocation: (location: Location) => void;
  onRetry?: () => void;
  onQuery: (query: string) => void;
  onAction: (href: string) => void;
  onReview: (entry?: Entry) => void;
  onHealth: () => void;
  onFix: (entry: Entry) => void;
}

const isolate = (value: string) => `\u2068${value}\u2069`;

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

function entryScrollTop(row: HTMLElement, scroller: HTMLElement) {
  return scroller === document.scrollingElement
    ? row.getBoundingClientRect().top
    : row.getBoundingClientRect().top -
        scroller.getBoundingClientRect().top -
        scroller.clientTop;
}

function isScrollableY(element: HTMLElement) {
  return /^(auto|scroll)$/.test(getComputedStyle(element).overflowY);
}

function trailingInset(element: HTMLElement, scroller: HTMLElement) {
  let total = 0;
  for (let node = element.parentElement; node; node = node.parentElement) {
    if (node === scroller) break;
    const style = getComputedStyle(node);
    total += parseFloat(style.paddingBlockEnd) || 0;
    total += parseFloat(style.borderBlockEndWidth) || 0;
    total += parseFloat(style.marginBlockEnd) || 0;
  }
  return total;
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
    phone: phoneRequested,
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
  const reviewHref = `${baseHref}?view=review`;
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
  const localFocus = useRef<KnowledgeFocusRequest | undefined>(undefined);
  const { focusStore } = props;
  const readFocus = () => (focusStore ? focusStore.read() : localFocus.current);
  const writeFocus = (request: KnowledgeFocusRequest | undefined) => {
    if (focusStore) focusStore.write(request);
    else localFocus.current = request;
  };
  const [opened, setOpened] = useState(0);
  const [width, setWidth] = useState(0);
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
  const available = width || 900;
  const columnWidth = available < 790 ? 224 : 280;
  const phone = phoneRequested || available < columnWidth + readingMinWidth;
  const pathKey = path.join("/");
  const prepareMotion = useTrailMotion(trailRef, pathKey);

  useLayoutEffect(() => {
    const element = pageRef.current;
    if (!element) return;
    const measure = () => {
      setWidth(element.clientWidth);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [invalidAddress]);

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
    if (width === 0 && !invalidAddress) return;
    writeFocus(undefined);
    const trail = trailRef.current;
    if (!trail) return;
    const columns = Array.from(
      trail.querySelectorAll<HTMLElement>("[data-column]"),
    );
    const current =
      columns.find(({ dataset }) => dataset.trailTrack === request.column) ??
      columns.at(-1);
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

  const hasWidth = width > 0;
  useLayoutEffect(() => {
    syncFocus();
  }, [pathKey, location.entryId, searching, spaceId, hasWidth]);

  const compactShell = useAppFrameCompact();
  const footerReady = usePhoneWorkspaceFooterReady();
  const hasEditDock =
    !listBlocked &&
    phone &&
    Boolean(
      entry && !entry.removed && canEdit && canWrite && props.entryEditDock,
    );
  const hasWaitingFooter = phone && Boolean(pendingReview);
  const shownEntry = useRef<string>(undefined);
  const noticed = props.pageNotice ?? Boolean(props.spaceBanner);
  // On a phone an entry opens inside the list, often below the screen.
  useLayoutEffect(() => {
    const id = phone ? location.entryId : undefined;
    const trail = trailRef.current;
    if (!id || !trail) {
      shownEntry.current = undefined;
      return;
    }
    const row = trail.querySelector<HTMLElement>(
      '[data-trail-row][aria-expanded="true"]',
    );
    if (!row) {
      shownEntry.current = undefined;
      return;
    }
    const frame = row.closest<HTMLElement>("[data-scroll-phone-workspace]");
    const inCompactShell =
      compactShell ||
      (frame !== null &&
        getComputedStyle(frame)
          .getPropertyValue("--app-shell-compact")
          .trim() === "1");
    if (
      inCompactShell &&
      (!compactShell || ((hasEditDock || hasWaitingFooter) && !footerReady))
    )
      return;
    const resolveScroller = () => {
      const main = row.closest<HTMLElement>("main");
      if (inCompactShell && main) {
        if (isScrollableY(main)) return main;
        const workspace = main.parentElement;
        if (workspace && isScrollableY(workspace)) return workspace;
      }
      return scrollContainer(row);
    };
    let scroller = resolveScroller();
    if (!scroller) return;
    let spacer = 0;
    const setSpacer = (next: number) => {
      if (Math.abs(next - spacer) <= 1) return;
      spacer = next;
      trail.style.paddingBlockEnd = next ? `${String(next)}px` : "";
    };
    const updateSpacer = () => {
      if (!scroller) return;
      const isDocument = scroller === document.scrollingElement;
      const available = isDocument ? window.innerHeight : scroller.clientHeight;
      const contentBottom =
        trail.getBoundingClientRect().bottom -
        spacer +
        trailingInset(trail, scroller);
      const remaining = contentBottom - row.getBoundingClientRect().top;
      setSpacer(Math.max(0, Math.ceil(available - remaining)));
    };
    const isNewEntry = shownEntry.current !== id;
    shownEntry.current = id;
    if (!noticed) {
      updateSpacer();
      if (isNewEntry)
        scroller.scrollBy({
          top: entryScrollTop(row, scroller),
          behavior: "instant",
        });
    }
    const observer = new ResizeObserver(() => {
      if (noticed) return;
      const nextScroller = resolveScroller();
      if (nextScroller !== scroller) {
        if (scroller) observer.unobserve(scroller);
        setSpacer(0);
        scroller = nextScroller;
        if (scroller) observer.observe(scroller);
      }
      updateSpacer();
    });
    observer.observe(trail);
    observer.observe(document.documentElement);
    observer.observe(scroller);
    return () => {
      observer.disconnect();
      trail.style.paddingBlockEnd = "";
    };
  }, [
    phone,
    location.entryId,
    noticed,
    compactShell,
    hasEditDock,
    hasWaitingFooter,
    footerReady,
  ]);

  const availableEntries = new Set(
    all
      .filter(({ removed, proposed }) => !removed && !proposed)
      .map(({ id }) => id),
  );
  const counts = countsFor(root, canReview, activity, asOf, availableEntries);
  const places = root.folders
    .filter(
      (folder) =>
        countsFor(folder, canReview, activity, asOf, availableEntries).fix > 0,
    )
    .map(({ name }) => name);
  const placeWords = format.list(
    places.length > 3
      ? [
          ...places.slice(0, 2).map(isolate),
          t("web.library.view.morePlaces", { count: places.length - 2 }),
        ]
      : places.map(isolate),
    "and",
  );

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

  function stepInto(depth: number) {
    writeFocus({
      spaceId,
      path: pathKey,
      id: path[depth + 1] ?? entry?.id,
      column: levels[depth + 1]?.id,
    });
    focusRow();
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
    names.length >= 12 ? `… › ${names.slice(-2).join(" › ")}` : undefined;
  const [openCommentRecord, setOpenCommentRecord] = useState<string>();
  const [dismissedCommentLink, setDismissedCommentLink] = useState<string>();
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
  const entryActions = commentRecord
    ? [
        ...(props.entryActions ?? []).filter(({ id }) => id !== commentAction),
        {
          id: commentAction,
          label: commentLauncher(t, commentRecord),
        },
      ]
    : props.entryActions?.filter(({ id }) => id !== commentAction);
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
    (!phone && shownComments
      ? renderComments(shownComments)
      : entry && (
          <KnowledgeReading
            {...{
              entry,
              root,
              folder: addressFolder,
              all,
              phone,
              activity,
              onEntry,
              onAction,
              onFix,
              waiting,
              changeLink: props.changeLink,
              asOf,
              baseHref,
              destination: { base: webBase, navigation },
              attachmentHref: allowedRouteHref(
                webBase,
                navigation,
                entry.attachment?.href,
                ["file", "file_link", "goal_check_file"],
                { spaceId },
              ),
              spaceName,
              canFix: canFix && canWrite,
              provenanceOpen: props.provenanceOpen,
            }}
          />
        ));

  const phoneEntryMenu = phone &&
    entry &&
    !entry.removed &&
    !props.entryHistory &&
    !props.entryEditor &&
    !searching && (
      <EntryMenu
        name={entry.name}
        proposed={entry.proposed}
        phone
        activity={activity}
        canEdit={canEdit && canWrite}
        disabled={!canWrite}
        actions={entryActions}
        pin={pin}
        onAction={handleEntryAction}
      />
    );

  let visible = levels.length;
  while (
    visible > 1 &&
    visible * columnWidth +
      Math.min(4, levels.length - visible) * 44 +
      readingMinWidth >
      available
  ) {
    visible -= 1;
  }
  const folded = levels.length - visible;
  const spines =
    folded > 4 || (levels.length >= 12 && folded > 1)
      ? [0, folded - 1]
      : Array.from({ length: folded }, (_, index) => index);
  const numbers = (folder: Folder, isPhone = false) => {
    const { entries, fresh, daily } = folderNumbers(folder);
    const facts: Fact[] = [
      {
        label: t("web.library.view.factEntries"),
        value: format.number(entries),
      },
    ];
    if (fresh > 0)
      facts.push({
        label: t("web.library.view.factNew"),
        value: format.number(fresh),
      });
    if (activity) {
      facts.push({
        label: t("web.library.view.factAgentReads"),
        value: format.number(daily.reduce((total, count) => total + count, 0)),
        figure: (
          <DailyBars counts={daily} variant={isPhone ? "phone" : "cover"} />
        ),
      });
    }
    return <FactList facts={facts} phone={isPhone} variant="cover" />;
  };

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
    const closing = phone && item.id === entry?.id;
    if (
      !closing &&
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
            entryId: closing ? undefined : item.id,
            id: item.id,
          }
        : undefined,
    );
    onLocation({
      path: path.slice(0, depth),
      entryId: closing ? undefined : item.id,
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
    return (
      <AddressStateView
        state="offline"
        phone={phoneRequested}
        onRetry={onRetry}
      />
    );
  }
  if (invalidAddress) {
    return (
      <AddressStateView
        state="unknown"
        phone={phoneRequested}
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
  const header = (
    <KnowledgeHeader
      key={pathKey}
      {...{ phone, onQuery, onHealth }}
      // Results can't show beside an editor, so neither does their field.
      searchable={searchable && !props.entryEditor}
      onAction={runAction}
      query={shownQuery}
      spacePageLayout={props.spacePageLayout}
      spaceMenu={!listBlocked && phone ? phoneEntryMenu : undefined}
      blocked={listBlocked}
      canEdit={canEdit && canWrite && !props.entryEditor}
      newEntryInPage={props.empty && !searching && !props.onConnectTool}
      canReview={canReview && canWrite}
      root={path.length === 0}
      contextLauncherRef={contextLauncher}
      contextOpen={contextOpening !== undefined}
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
      places={placeWords}
      activity={activity}
      order={order}
      onOrder={(next) => {
        onLocation({ ...location, order: next });
      }}
      fixCount={
        !listBlocked && activity && !props.empty && !path.length && !entry
          ? counts.fix
          : undefined
      }
      onReview={() => {
        onReview();
      }}
      facts={
        !listBlocked &&
        phone &&
        !path.length &&
        !entry &&
        !props.empty &&
        numbers(root, true)
      }
    />
  );
  return (
    <article
      ref={pageRef}
      className={styles.page}
      data-phone={phone || undefined}
      data-phone-content-scroll={phone || undefined}
      data-knowledge-view=""
      data-space-page={props.spacePageLayout || undefined}
      data-page-column={props.spacePageLayout ? "wide" : "library"}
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
        !(phoneRequested && props.entryEditor) && <FrameOfflineNotice />
      )}
      {!phone && pendingReview && (
        <KnowledgeWaiting
          waiting={pendingReview}
          phone={false}
          onOpen={() => {
            onReview(entry);
          }}
        />
      )}
      {own &&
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
        <div className={styles.trail}>
          {phone ? (
            <PathBar levels={levels} count={entryCount(at)} onStep={step} />
          ) : (
            <>
              <KnowledgeColumn
                folder={root}
                depth={0}
                {...{ path, levels, entry }}
                rowHref={rowHref}
                options={columnOptions}
                tight={columnWidth === 224}
                onStep={step}
                onOpen={openColumn}
              />
              {path.length > 0 && (
                <Spine folder={at} depth={path.length} onOpen={() => {}} />
              )}
            </>
          )}
          <div className={styles.editorPane}>
            <VisuallyHidden render={<h2 />}>
              {entry?.name ?? t("web.library.view.newEntry")}
            </VisuallyHidden>
            {props.entryEditor}
          </div>
        </div>
      ) : (
        <div className={styles.trail} ref={trailRef}>
          {phone ? (
            entry?.removed ? (
              <>
                {path.length > 0 && (
                  <PathBar
                    levels={levels}
                    count={entryCount(at)}
                    onStep={step}
                  />
                )}
                {props.entryHistory ? (
                  <VisuallyHidden render={<h2 />}>
                    {t("web.library.view.removedEntry")}
                  </VisuallyHidden>
                ) : (
                  <Cover title={entry.name} hue={at.hue} variant="entry" />
                )}
                {reading}
              </>
            ) : (
              <KnowledgeColumn
                key={`${at.id}:${order}`}
                folder={at}
                order={order}
                depth={path.length}
                {...{ path, levels, entry, opened, reading, limit }}
                facts={!entry && numbers(at, true)}
                rowHref={rowHref}
                options={columnOptions}
                phone
                tight={false}
                onStep={step}
                onOpen={openColumn}
              />
            )
          ) : (
            <>
              {spines.map((index) => {
                const folder = levels[index];
                return (
                  folder && (
                    <Spine
                      key={folder.id}
                      folder={folder}
                      depth={index}
                      onOpen={(keyboard) => {
                        step(index, keyboard);
                      }}
                    />
                  )
                );
              })}
              {levels.slice(folded).map((folder, index) => (
                <KnowledgeColumn
                  key={`${folder.id}:${folder === at ? order : "name"}`}
                  folder={folder}
                  order={folder === at ? order : undefined}
                  depth={index + folded}
                  {...{ path, levels, entry, opened }}
                  rowHref={rowHref}
                  limit={folder === at ? limit : undefined}
                  options={columnOptions}
                  tight={columnWidth === 224}
                  onStep={step}
                  onForward={stepInto}
                  onOpen={openColumn}
                />
              ))}
              <div className={styles.pane} data-trail-track="reading">
                {entry ? (
                  <>
                    <Cover
                      title={
                        props.entryHistory
                          ? entry.removed
                            ? t("web.library.view.removedEntry")
                            : t("web.library.view.history")
                          : entry.name
                      }
                      note={
                        props.entryHistory
                          ? entry.name
                          : (shortPath ?? fullPath)
                      }
                      fullNote={shortPath ? fullPath : undefined}
                      hue={at.hue}
                      variant="entry"
                    >
                      {!entry.removed && !props.entryHistory && (
                        <div className={styles.coverTools}>
                          {canEdit && canWrite && !entry.proposed && (
                            <Button
                              size="lg"
                              variant="ghost"
                              className={styles.coverEdit}
                              onClick={() => {
                                handleEntryAction("/edit");
                              }}
                            >
                              {t("web.library.view.edit")}
                            </Button>
                          )}
                          <EntryMenu
                            name={entry.name}
                            proposed={entry.proposed}
                            activity={activity}
                            canEdit={canEdit && canWrite}
                            disabled={!canWrite}
                            actions={entryActions}
                            pin={pin}
                            onAction={handleEntryAction}
                            cover
                          />
                        </div>
                      )}
                    </Cover>
                    {reading}
                  </>
                ) : (
                  <>
                    <Cover
                      title={
                        path.length ? at.name : t("web.library.view.everything")
                      }
                      hue={at.hue}
                    >
                      {numbers(at)}
                    </Cover>
                    {activity && (
                      <ReadMost
                        entries={entriesIn(at)}
                        hue={at.hue}
                        onEntry={onEntry}
                      />
                    )}
                    {!entryCount(at) && !at.folders.length ? (
                      <p className={styles.note}>
                        {t("web.library.view.emptyFolder")}
                      </p>
                    ) : !activity ? (
                      <p className={styles.note}>
                        {at.folders.length > 0
                          ? t("web.library.view.pickFolder")
                          : t("web.library.view.pickEntry")}
                      </p>
                    ) : null}
                  </>
                )}
              </div>
            </>
          )}
        </div>
      )}
      {hasEditDock && (
        <PhoneWorkspaceFooter>
          <Dock>
            <Button
              size="touch"
              variant="primary"
              onClick={() => {
                onAction("/edit");
              }}
            >
              {t("web.library.view.edit")}
            </Button>
          </Dock>
        </PhoneWorkspaceFooter>
      )}
      {hasWaitingFooter && pendingReview && (
        <PhoneWorkspaceFooter>
          <KnowledgeWaiting
            waiting={pendingReview}
            phone
            onOpen={() => {
              onReview(entry);
            }}
          />
        </PhoneWorkspaceFooter>
      )}
      {phone && (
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
      )}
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
