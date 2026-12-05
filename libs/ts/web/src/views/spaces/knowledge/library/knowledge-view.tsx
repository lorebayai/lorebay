"use client";

import { isReleased } from "../../../../release";
import { copyText } from "../../../../shell/copy-text";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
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
import { CardTitle } from "@lorebay/ui/card";
import { TrailRow, useTrailMotion, type TrailItem } from "@lorebay/ui/column";
import { Cover } from "@lorebay/ui/cover";
import type { RecordPinControls } from "@lorebay/ui/pin-button";
import { EntryMenu } from "@lorebay/ui/reading";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { Dock, SpacePageLoading } from "@lorebay/ui/space-list";
import { PathBar, Spine } from "@lorebay/ui/spine";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useContext, useLayoutEffect, useRef, useState } from "react";
import {
  CommentsPanel,
  commentLauncher,
  type RecordComments,
} from "../../comments/comments-panel";
import {
  OverlayPresence,
  type OverlayLifecycle,
} from "../../../../shell/overlay-presence";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  NoListMatches,
  OfflineNotice,
  PageListState,
} from "../../../../shell/state-view";
import {
  ChangedLately,
  EmptyCopy,
  ExampleRow,
  KnowledgeCards,
  KnowledgeDeck,
  ReadMost,
  RulesLimit,
  type KnowledgeCardItem,
  type KnowledgeChangedLately,
} from "./folder-pane";
import {
  KnowledgeColumn,
  KnowledgeRowLink,
  knowledgeItems,
  trailEntry,
} from "./knowledge-column";
import { KnowledgeHeader } from "./knowledge-header";
import { KnowledgeReading } from "./knowledge-reading";
import { KnowledgeWaiting } from "./knowledge-waiting";
import {
  countsFor,
  entriesIn,
  entryAddress,
  entryCount,
  folderNumbers,
  knowledgeHref,
  levelsAt,
  searchKnowledge,
  type Entry,
  type Folder,
  type KnowledgeOrder,
  type Location,
  type Waiting,
} from "./model";
import styles from "./knowledge-view.module.css";

export type { Waiting } from "./model";
export type { KnowledgeChangedLately } from "./folder-pane";
export type KnowledgeViewChoice = "decks" | "list";

const readingMinWidth = 410;

export interface KnowledgeViewProps extends SceneNavigation {
  root: Folder;
  location: Location;
  /** The current person's Knowledge choice in this namespace. */
  viewChoice?: KnowledgeViewChoice;
  onViewChoice?: (
    view: KnowledgeViewChoice,
    target: { namespace: string },
  ) => void;
  /** Counts and ordered entry IDs for the current space's three recency groups. */
  changedLately?: KnowledgeChangedLately;
  /** The caller's presentation for the Changed lately address. */
  changedLatelyOpen?: boolean;
  query: string;
  phone: boolean;
  canReview: boolean;
  canEdit: boolean;
  canFix: boolean;
  canSeeProposed?: boolean;
  edge?: string;
  empty?: boolean;
  canCopyPrompt?: boolean;
  emptyPrompt?: string;
  connectStep?: { label: string; onOpen: () => void };
  ruleUse?: number;
  ruleLimitAttempt?: { required: number; remaining: number };
  rulesLimitSetBy?: string;
  asOf?: string;
  spaceName?: string;
  waiting?: Waiting;
  entryComments?: { entryId: string; record: RecordComments };
  entryActions?: readonly { id: string; label: string; disabled?: boolean }[];
  pin?: RecordPinControls;
  readOnlyNotice?: React.ReactNode;
  onBackToSpaces?: () => void;
  entryEditor?: React.ReactNode;
  entryHistory?: React.ReactNode;
  entryEditDock?: boolean;
  spacePageLayout?: boolean;
  provenanceOpen?: boolean;
  onLocation: (location: Location) => void;
  onRetry?: () => void;
  onQuery: (query: string) => void;
  onAction: (href: string) => void;
  onReview: (entry?: Entry) => void;
  onHealth: () => void;
  onFix: (entry: Entry) => void;
}

function retryKnowledge() {
  window.location.reload();
}

export function KnowledgeView(props: KnowledgeViewProps) {
  const frameBase = useContext(FrameWebBase);
  const { namespace, spaceId, spaceSlug, navigation } = props;
  const [localChoice, setLocalChoice] = useState<{
    namespace: string;
    view: KnowledgeViewChoice;
  }>({
    namespace,
    view: "decks",
  });
  if (localChoice.namespace !== namespace)
    setLocalChoice({ namespace, view: "decks" });
  const choice =
    props.viewChoice ??
    (localChoice.namespace === namespace ? localChoice.view : "decks");
  function chooseView(next: KnowledgeViewChoice) {
    if (choice === next) return;
    if (props.viewChoice === undefined)
      setLocalChoice({ namespace, view: next });
    props.onViewChoice?.(next, { namespace });
  }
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
      viewChoice={choice}
      onViewChoice={
        props.viewChoice !== undefined && !props.onViewChoice
          ? undefined
          : chooseView
      }
    />
  );
}

function KnowledgeLibrary(
  props: KnowledgeViewProps & { baseHref: string; webBase: string },
) {
  const {
    root,
    location,
    query,
    phone: phoneRequested,
    navigation,
    namespace,
    spaceId,
    webBase,
    canReview,
    canEdit,
    canFix,
    canSeeProposed = canReview,
    waiting,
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
  } = props;
  const activity = true;
  const decksReleased = isReleased("knowledge_view", navigation.released);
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
  const searching = Boolean(shownQuery.trim());
  const results = searching
    ? searchKnowledge(at, levels, shownQuery, canSeeProposed)
    : undefined;
  const pageRef = useRef<HTMLElement>(null);
  const trailRef = useRef<HTMLDivElement>(null);
  const focus = useRef<{ id?: string } | undefined>(undefined);
  const [width, setWidth] = useState(0);
  const [manualCopy, setManualCopy] = useState<string>();
  const [copyStatus, setCopyStatus] = useState("");
  const currentPath = allowedRouteHref(
    webBase,
    navigation,
    knowledgeHref(baseHref, addressLevels, entry),
    "knowledge",
    { spaceId },
  );
  function copyLink() {
    if (!currentPath) return;
    const href = new URL(currentPath, window.location.origin).href;
    void copyText(href).then(
      () => {
        setManualCopy(undefined);
        setCopyStatus("Link copied");
      },
      () => {
        setManualCopy(href);
        setCopyStatus("Copy the link manually");
      },
    );
  }
  function runAction(action: string) {
    if (action === "/copy-link") copyLink();
    else if (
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
  const [laidOutFolder, setLaidOutFolder] = useState<string>();
  const [recentLocal, setRecentLocal] = useState(false);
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

  useLayoutEffect(() => {
    const request = focus.current;
    const trail = trailRef.current;
    if (!request || !trail) return;
    focus.current = undefined;
    const columns = trail.querySelectorAll<HTMLElement>("[data-column]");
    const current = columns[columns.length - 1];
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
  }, [pathKey, location.entryId, searching, laidOutFolder]);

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
  const placeWords = new Intl.ListFormat("en-US", {
    style: "long",
    type: "conjunction",
  }).format(places);

  function onEntry(id: string) {
    const address = entryAddress(root, id);
    if (address) {
      if (id !== location.entryId || query) focus.current = { id };
      if (query) onQuery("");
      const projected = at.entries.find(
        (item) => item.id === id,
      )?.canonicalPath;
      onLocation(projected ? { ...address, trail: path } : address);
    }
  }

  function step(depth: number, keyboard = false) {
    if (keyboard)
      focus.current = { id: depth < path.length ? path[depth] : entry?.id };
    if (depth !== path.length && !phone) prepareMotion(-1, keyboard);
    if (depth === 0) setLaidOutFolder(undefined);
    onLocation({ path: path.slice(0, depth) });
  }

  const columnOptions = {
    canReview,
    canSeeProposed,
    activity,
    asOf,
    availableEntries,
  };
  const limit = at.id === "rules" && (
    <RulesLimit
      count={entryCount(at)}
      percent={props.ruleUse}
      attempt={props.ruleLimitAttempt}
      setBy={props.rulesLimitSetBy ?? "Lorebay"}
      phone={phone}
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
          ...(canWrite
            ? {}
            : {
                onSend: undefined,
                onEdit: undefined,
                onDelete: undefined,
                onRemoveText: undefined,
              }),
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
          label: commentLauncher(commentRecord),
        },
      ]
    : props.entryActions?.filter(({ id }) => id !== commentAction);
  const pin =
    isReleased("pins", navigation.released) && canWrite && !invalidAddress
      ? props.pin
      : undefined;

  function focusEntryMenu() {
    return Array.from(
      pageRef.current?.querySelectorAll<HTMLButtonElement>(
        "button[aria-label]",
      ) ?? [],
    ).find(
      (button) =>
        button.getAttribute("aria-label") === `More for ${entry?.name ?? ""}`,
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
    const facts: Fact[] = [{ label: "Entries", value: entries }];
    if (fresh > 0) facts.push({ label: "New", value: fresh });
    facts.push({
      label: "Agent reads, 14 days",
      value: daily
        .reduce((total, count) => total + count, 0)
        .toLocaleString("en-US"),
      figure: (
        <DailyBars counts={daily} variant={isPhone ? "phone" : "cover"} />
      ),
    });
    return <FactList facts={facts} phone={isPhone} variant="cover" />;
  };

  function openColumn(
    folder: Folder,
    depth: number,
    item: TrailItem,
    keyboard: boolean,
  ) {
    if (item.kind === "folder") {
      if (path[depth] !== item.id || depth + 1 !== path.length) {
        focus.current = keyboard ? {} : undefined;
        if (!phone) prepareMotion(1, keyboard);
      }
      onLocation({ path: [...path.slice(0, depth), item.id] });
      return;
    }
    const closing = phone && item.id === entry?.id;
    if (
      !closing &&
      folder.entries.some(
        ({ id, canonicalPath }) => id === item.id && canonicalPath,
      )
    ) {
      if (keyboard) focus.current = { id: item.id };
      onEntry(item.id);
      return;
    }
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
        backLabel="Back to Spaces"
        onBack={
          props.onBackToSpaces ??
          (() => {
            onAction("/spaces");
          })
        }
      />
    );
  }

  const rootModes =
    decksReleased &&
    !listBlocked &&
    !searching &&
    !path.length &&
    !entry &&
    !props.entryEditor &&
    !props.entryHistory;
  const recentHref =
    decksReleased && props.changedLately
      ? allowedRouteHref(
          webBase,
          navigation,
          `${baseHref}?view=recent`,
          "knowledge",
          { spaceId },
        )
      : undefined;
  if (recentLocal && !recentHref) setRecentLocal(false);
  const recentOpen =
    rootModes &&
    Boolean(recentHref) &&
    (props.changedLatelyOpen ?? recentLocal);
  const decks = rootModes && !recentOpen && props.viewChoice === "decks";
  const folderGrid =
    decksReleased &&
    props.viewChoice === "decks" &&
    path.length === 1 &&
    path[0] === laidOutFolder &&
    !entry &&
    !props.entryHistory;

  function cardHref(target: Location, record?: Entry) {
    const targetLevels = levelsAt(root, target.path);
    if (targetLevels.length !== target.path.length + 1) return;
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
    const rulesFolder =
      !record && target.path.length === 1 && target.path[0] === "rules";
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

  function rowHref(folder: Folder, depth: number, item: TrailItem) {
    const parentPath = path.slice(0, depth);
    if (item.kind === "folder")
      return cardHref({ path: [...parentPath, item.id] });
    const record = folder.entries.find(({ id }) => id === item.id);
    return (
      record &&
      cardHref(
        { path: record.canonicalPath ?? parentPath, entryId: record.id },
        record,
      )
    );
  }

  function cardForEntry(
    item: TrailItem,
    record: Entry,
    target: Location,
  ): KnowledgeCardItem {
    return {
      item,
      summary: record.summary,
      rule: record.rule,
      href: cardHref(target, record),
      onOpen: () => {
        focus.current = { id: record.id };
        onLocation(target);
      },
    };
  }

  function cardsIn(
    folder: Folder,
    parentPath: readonly string[],
    sort: KnowledgeOrder,
    fanLimit?: number,
  ) {
    const { folders, entries } = knowledgeItems(
      folder,
      parentPath.length,
      columnOptions,
      sort,
    );
    const records = new Map(
      folder.entries.map((record) => [record.id, record]),
    );
    const visibleFolders =
      fanLimit === undefined ? folders : folders.slice(0, fanLimit);
    const visibleEntries =
      fanLimit === undefined
        ? entries
        : entries.slice(0, Math.max(1, fanLimit - visibleFolders.length));
    const folderCards = visibleFolders.map((item): KnowledgeCardItem => {
      const target = { path: [...parentPath, item.id] };
      return {
        item,
        href: cardHref(target),
        onOpen: () => {
          focus.current = {};
          onLocation(target);
        },
      };
    });
    const entryCards = visibleEntries.flatMap((item) => {
      const record = records.get(item.id);
      if (!record) return [];
      return [
        cardForEntry(item, record, {
          path: record.canonicalPath ?? parentPath,
          entryId: record.id,
          trail: record.canonicalPath ? parentPath : undefined,
        }),
      ];
    });
    return { folderCards, entryCards };
  }

  const recentEntries = recentOpen
    ? new Map(all.map((record) => [record.id, record]))
    : undefined;
  const recent = recentHref && props.changedLately && (
    <ChangedLately
      facts={props.changedLately}
      open={recentOpen}
      href={recentOpen ? baseHref : recentHref}
      onOpen={
        props.changedLatelyOpen !== undefined
          ? navigation.onNavigate
          : (href) => {
              setRecentLocal(!recentOpen);
              navigation.onNavigate?.(href);
            }
      }
      cardFor={(id) => {
        const record = recentEntries?.get(id);
        if (!record || record.removed || (record.proposed && !canSeeProposed))
          return;
        const target = entryAddress(root, id);
        return target
          ? cardForEntry(trailEntry(record, columnOptions), record, target)
          : undefined;
      }}
    />
  );

  const rootFolders = decks
    ? new Map(root.folders.map((folder) => [folder.id, folder]))
    : undefined;
  const rootItems = decks
    ? knowledgeItems(root, 0, columnOptions, order)
    : undefined;
  const rules = rootFolders?.get("rules");
  const rulesHref = rules && cardHref({ path: [rules.id] });
  const ordinaryFolders = rootItems?.folders.filter(({ id }) => id !== "rules");
  const deckLanding = rootFolders && rootItems && (
    <>
      {!phone && (
        <Cover title="Everything" hue={root.hue}>
          {numbers(root)}
        </Cover>
      )}
      {ordinaryFolders && ordinaryFolders.length > 0 && (
        <ul className={styles.decks} role="list" aria-label="Folders">
          {ordinaryFolders.map((folder) => {
            const record = rootFolders.get(folder.id);
            if (!record) return null;
            const folderPath = [folder.id];
            const { folderCards, entryCards } = cardsIn(
              record,
              folderPath,
              "reads",
              5,
            );
            return (
              <KnowledgeDeck
                key={folder.id}
                folder={folder}
                cover={entryCards[0]}
                cards={[...folderCards, ...entryCards].slice(0, 5)}
                phone={phone}
                onLayout={
                  cardHref({ path: folderPath })
                    ? () => {
                        focus.current = {};
                        setLaidOutFolder(folder.id);
                        onLocation({ path: folderPath });
                      }
                    : undefined
                }
              />
            );
          })}
        </ul>
      )}
      {rootItems.entries.length > 0 && (
        <ul
          className={styles.resultRows}
          role="list"
          aria-label="Top-level entries"
          data-phone={phone || undefined}
        >
          {rootItems.entries.map((item) => (
            <li key={item.id}>
              <KnowledgeRowLink
                item={item}
                phone={phone}
                href={rowHref(root, 0, item)}
                onOpen={(keyboard) => {
                  openColumn(root, 0, item, keyboard);
                }}
              />
            </li>
          ))}
        </ul>
      )}
      {rules && rulesHref && (
        <div className={styles.modeHeading}>
          <RulesLimit
            count={entryCount(rules)}
            percent={props.ruleUse}
            setBy={props.rulesLimitSetBy ?? "Lorebay"}
            compact
          />
          <Button
            variant="ghost"
            size={phone ? "touch" : "page-action"}
            render={<a href={rulesHref} />}
            onClick={(event) => {
              followRouteLink(event, rulesHref, () => {
                setLaidOutFolder(undefined);
                onLocation({ path: [rules.id] });
              });
            }}
          >
            All rules
          </Button>
        </div>
      )}
      {recent}
    </>
  );
  const folderCards = folderGrid ? cardsIn(at, path, order) : undefined;

  const banner = edge === "readonly" && props.readOnlyNotice;
  const header = (
    <KnowledgeHeader
      key={pathKey}
      {...{ phone, onQuery, onHealth, searchable }}
      onAction={runAction}
      query={shownQuery}
      spacePageLayout={props.spacePageLayout}
      spaceMenu={!listBlocked && phone ? phoneEntryMenu : undefined}
      blocked={listBlocked}
      canEdit={canEdit && canWrite && !props.entryEditor}
      canReview={canReview && canWrite}
      root={path.length === 0}
      places={placeWords}
      activity={activity}
      order={order}
      onOrder={(next) => {
        onLocation({ ...location, order: next });
      }}
      fixCount={!listBlocked && !path.length && !entry ? counts.fix : undefined}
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
      data-knowledge-view=""
      data-space-page={props.spacePageLayout || undefined}
      data-entry-workflow={
        props.entryEditor ? "edit" : props.entryHistory ? "history" : undefined
      }
    >
      <VisuallyHidden role="status">{copyStatus}</VisuallyHidden>
      {manualCopy &&
        currentPath &&
        new URL(manualCopy).pathname ===
          new URL(currentPath, "https://lorebay.example.com").pathname && (
          <ManualCopy value={manualCopy} label="Knowledge link" />
        )}
      {banner ? (
        <div className={styles.headerWithBanner}>
          {banner}
          {header}
        </div>
      ) : (
        header
      )}
      {edge === "readonly" && !props.readOnlyNotice && (
        <p className={styles.notice} role="status">
          This space is read-only.
        </p>
      )}
      {edge === "offline" && (
        <OfflineNotice onRetry={onRetry}>
          You’re offline. You can read the entries already loaded.
        </OfflineNotice>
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
      {rootModes && !recentOpen && !props.empty && (
        <div className={styles.modeHeading}>
          {decks && ordinaryFolders && ordinaryFolders.length > 0 && (
            <CardTitle>Folders</CardTitle>
          )}
          {props.onViewChoice && edge !== "offline" && (
            <SegmentedControl
              aria-label="Knowledge view"
              className={styles.modeChoice}
              value={props.viewChoice}
              size={phone ? "touch" : undefined}
              onValueChange={(value) => {
                if (value === "decks" || value === "list")
                  props.onViewChoice?.(value, { namespace });
              }}
            >
              <SegmentedControlItem value="decks">Decks</SegmentedControlItem>
              <SegmentedControlItem value="list">List</SegmentedControlItem>
            </SegmentedControl>
          )}
        </div>
      )}
      {loadError ? (
        <PageListState
          title="Knowledge couldn’t load"
          line="Try again to see the entries in this library."
          pose="error"
          action={{ label: "Try again", onClick: onRetry }}
        />
      ) : busy ? (
        <SpacePageLoading
          page="knowledge-entry"
          release={1}
          phone={phone}
          showTitle={false}
        />
      ) : results ? (
        <section className={styles.results} aria-label="Search results">
          {results.length ? (
            <div className={styles.resultHead}>
              <p role="status">{String(results.length)} found</p>
            </div>
          ) : (
            <NoListMatches
              message="No match"
              onClear={() => {
                onQuery("");
              }}
            />
          )}
          <ul className={styles.resultRows} data-phone={phone || undefined}>
            {results.map(({ entry: item, place, snippet }) => (
              <li key={item.id}>
                <TrailRow
                  item={trailEntry(item, columnOptions)}
                  phone={phone}
                  note={`${place || "Everything"}${snippet ? ` · ${snippet}` : ""}`}
                  onOpen={(keyboard) => {
                    focus.current = keyboard ? { id: item.id } : undefined;
                    onEntry(item.id);
                  }}
                />
              </li>
            ))}
          </ul>
        </section>
      ) : recentOpen && recent ? (
        recent
      ) : props.empty ? (
        <div className={styles.trail} data-empty="">
          {phone ? (
            <>
              <Cover title="Everything" hue={root.hue} variant="empty">
                {numbers(root)}
              </Cover>
              <ul className={styles.samples}>
                <ExampleRow />
              </ul>
              <EmptyCopy
                phone
                prompt={
                  canWrite && props.canCopyPrompt
                    ? props.emptyPrompt
                    : undefined
                }
                connect={props.connectStep}
              />
            </>
          ) : (
            <>
              <ul className={styles.emptyColumn}>
                <ExampleRow />
              </ul>
              <div className={styles.pane}>
                <Cover title="Everything" hue={root.hue} variant="empty">
                  {numbers(root)}
                </Cover>
                <EmptyCopy
                  phone={false}
                  prompt={
                    canWrite && props.canCopyPrompt
                      ? props.emptyPrompt
                      : undefined
                  }
                  connect={props.connectStep}
                />
              </div>
            </>
          )}
        </div>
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
              {entry?.name ?? "New entry"}
            </VisuallyHidden>
            {props.entryEditor}
          </div>
        </div>
      ) : deckLanding ? (
        deckLanding
      ) : folderCards ? (
        <div
          ref={trailRef}
          className={styles.folderGrid}
          tabIndex={-1}
          role="region"
          aria-label={`${at.name} cards`}
        >
          <div className={styles.modeHeading}>
            <PathBar levels={levels} count={entryCount(at)} onStep={step} />
            <Button
              variant="ghost"
              size={phone ? "touch" : "page-action"}
              onClick={() => {
                focus.current = {};
                setLaidOutFolder(undefined);
              }}
            >
              List
            </Button>
          </div>
          <Cover title={at.name} hue={at.hue}>
            {numbers(at, phone)}
          </Cover>
          {limit}
          <KnowledgeCards
            cards={[...folderCards.folderCards, ...folderCards.entryCards]}
          />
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
                  <VisuallyHidden render={<h2 />}>Removed entry</VisuallyHidden>
                ) : (
                  <Cover title={entry.name} hue={at.hue} variant="entry" />
                )}
                {reading}
              </>
            ) : (
              <KnowledgeColumn
                key={order}
                folder={at}
                order={order}
                depth={path.length}
                {...{ path, levels, entry, reading, limit }}
                rowHref={decksReleased ? rowHref : undefined}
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
                  key={folder === at ? `${folder.id}:${order}` : folder.id}
                  folder={folder}
                  order={folder === at ? order : undefined}
                  depth={index + folded}
                  {...{ path, levels, entry }}
                  rowHref={decksReleased ? rowHref : undefined}
                  limit={folder === at ? limit : undefined}
                  options={columnOptions}
                  tight={columnWidth === 224}
                  onStep={step}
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
                            ? "Removed entry"
                            : "History"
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
                      )}
                    </Cover>
                    {reading}
                  </>
                ) : (
                  <>
                    <Cover
                      title={path.length ? at.name : "Everything"}
                      hue={at.hue}
                    >
                      {numbers(at)}
                    </Cover>
                    <ReadMost
                      entries={entriesIn(at)}
                      hue={at.hue}
                      onEntry={onEntry}
                    />
                    {!entryCount(at) && !at.folders.length && (
                      <p className={styles.note}>This folder is empty.</p>
                    )}
                  </>
                )}
              </div>
            </>
          )}
        </div>
      )}
      {!listBlocked &&
        phone &&
        entry &&
        !entry.removed &&
        canEdit &&
        canWrite &&
        props.entryEditDock && (
          <Dock>
            <Button
              size="touch"
              variant="primary"
              onClick={() => {
                onAction("/edit");
              }}
            >
              Edit
            </Button>
          </Dock>
        )}
      {phone && pendingReview && (
        <KnowledgeWaiting
          waiting={pendingReview}
          phone
          onOpen={() => {
            onReview(entry);
          }}
        />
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
    </article>
  );
}
