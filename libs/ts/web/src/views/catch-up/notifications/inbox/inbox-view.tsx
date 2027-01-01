"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import type { KindActor } from "@lorebay/ui/kind-mark";
import { MenuItem } from "@lorebay/ui/menu";
import { LoadMore } from "@lorebay/ui/load-more";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import { emptyReason } from "../../../spaces/requests/waiting-on-you/decision-reason";
import {
  RequestEnd,
  RequestEndMenu,
} from "../../../spaces/requests/waiting-on-you/request-end";
import { ArrowLeft } from "lucide-react";
import { UnsentWords } from "@lorebay/ui/unsent-words";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  Tabs,
  TabsIndicator,
  TabsList,
  TabsPanel,
  TabsTab,
} from "@lorebay/ui/tabs";
import {
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import {
  type DecisionDetails,
  type Request,
} from "../../../spaces/requests/request";
import { isReleased } from "../../../../capabilities";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  routeIsVisible,
  viewStateKey,
} from "../../../../shell/route-navigation";
import type { DeclineReasons } from "../../../spaces/requests/waiting-on-you/review-evidence";
import {
  AppFrame,
  FrameInboxKey,
  FrameWebBase,
  PhoneHeaderEnd,
  type AppFrameProps,
} from "../../../../shell/app-frame";
import { listStep } from "../../../../shell/list-keys";
import {
  clearBackTarget,
  leaveBackStep,
  useBackStep,
} from "../../../../shell/back-step";
import { useDraftMoveHold } from "../../../../shell/hold-move";
import {
  useForgetKeptDraft,
  useKeptEntries,
  useKeptDraft,
} from "../../../../shell/kept-draft";
import {
  ConfirmDialogPresence,
  fadesConfirmation,
} from "../../../../shell/confirm-dialog-presence";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  NoListMatches,
  OfflineNotice,
  PageListState,
} from "../../../../shell/state-view";
import { isOpenRequest, type Activity } from "./activity";
import { AllList } from "./all";
import { FailedWrites } from "./failed-writes";
import {
  defaultInboxDisplay,
  InboxControls,
  type InboxDisplayChoice,
} from "./inbox-controls";
import {
  countLabel,
  isTakenBack,
  kindLabel,
  kindSelectKey,
  pagingStates,
  requestSubject,
  requestWaits,
  requestWords,
  verbLabel,
  type InboxSubject,
  type InboxDecisionBinding,
  type InboxDecisionResult,
  type InboxSelection,
  type InboxViewProps,
} from "./inbox-model";
import { InboxPane } from "./inbox-pane";
import { InboxRecord, receiptOf } from "./inbox-record";
import { NewForYou } from "./new-for-you";
import { LoadingActivity, LoadingPane, LoadingRows } from "./state-view";
import { TakeBackDialog } from "../../../spaces/requests/take-back-dialog";
import { WaitingList } from "./waiting-list";
import css from "./inbox-view.module.css";

export type { InboxViewProps } from "./inbox-model";

export function inboxEmptyTitle(t: Translate, name?: string, waitsOn?: string) {
  if (waitsOn !== undefined)
    return t.rich("web.catchUp.inbox.waitingOnName", {
      name: waitsOn,
      v: (chunks) => <bdi>{chunks}</bdi>,
    });
  return name === undefined
    ? t("web.catchUp.inbox.nothingWaitingWithoutNamespace")
    : t.rich("web.catchUp.inbox.nothingWaiting", {
        name,
        v: (chunks) => <bdi>{chunks}</bdi>,
      });
}

const onePage = 25;

function InboxTabs({
  hidden,
  allTab,
  tab,
  count,
  title,
  controls,
  onChange,
  children,
}: {
  hidden?: boolean;
  allTab: boolean;
  tab: InboxViewProps["tab"];
  count?: number;
  title?: ReactNode;
  controls?: ReactNode;
  onChange: (value: InboxViewProps["tab"] | null) => void;
  children: ReactNode;
}) {
  const t = useTranslations();
  const fmt = useFormats();
  if (hidden) return null;
  if (!allTab) {
    return (
      <>
        {(title || controls) && (
          <div className={css.headerRow}>
            {title}
            {controls && <div className={css.headerControls}>{controls}</div>}
          </div>
        )}
        {children}
      </>
    );
  }
  return (
    <Tabs value={tab} onValueChange={onChange}>
      <div className={css.headerRow}>
        {title}
        <TabsList
          aria-label={t("web.catchUp.inbox.viewsAria")}
          className={css.tabList}
        >
          <TabsTab value="waiting">
            {t("web.catchUp.inbox.waitingTab")}
            {count !== undefined && (
              <span className={css.tabCount}>{countLabel(t, fmt, count)}</span>
            )}
          </TabsTab>
          <TabsTab value="all">{t("web.catchUp.inbox.allTab")}</TabsTab>
          <TabsIndicator />
        </TabsList>
        {controls && <div className={css.headerControls}>{controls}</div>}
      </div>
      {children}
    </Tabs>
  );
}

function InboxEndBar({
  phone,
  back,
  children,
}: {
  phone: boolean;
  back: () => void;
  children?: ReactNode;
}) {
  const t = useTranslations();
  return (
    <div className={css.endBar} data-phone-header={phone || undefined}>
      <Button
        variant="ghost"
        size={phone ? "touch" : undefined}
        leadingIcon={ArrowLeft}
        onClick={back}
      >
        {t("web.catchUp.inbox.title")}
      </Button>
      {children}
    </div>
  );
}

function LinkedRequestEnd({
  id,
  title,
  phone,
  action,
}: {
  id: string;
  title: string;
  phone: boolean;
  action: ReactNode;
}) {
  const [draft] = useKeptDraft(id, "answer", "");
  const [decline] = useKeptDraft(id, "decline", emptyReason);
  const words = draft.trim() ? draft : decline.text;
  return (
    <RequestEnd
      closed
      phone={phone}
      pageHeading
      title={title}
      action={action}
      keepActionVisible={Boolean(words.trim())}
    >
      <UnsentWords words={words} phone={phone} scrollable copyInHeading />
    </RequestEnd>
  );
}

function WaitingPanel({
  allTab,
  children,
}: {
  allTab: boolean;
  children: ReactNode;
}) {
  return allTab ? (
    <TabsPanel value="waiting" className={css.tabPanel}>
      {children}
    </TabsPanel>
  ) : (
    <div className={css.tabPanel}>{children}</div>
  );
}

function InboxFrame({
  view,
  children,
  ...frameProps
}: {
  view: InboxViewProps;
  children: ReactNode;
} & Partial<
  Pick<
    AppFrameProps,
    | "breadcrumb"
    | "counts"
    | "onInboxKey"
    | "onInboxNavigate"
    | "phoneWorkspaceFooter"
    | "phoneHeaderEnd"
    | "title"
  >
>) {
  if (!view.frame) return children;
  return (
    <AppFrame
      {...view.frame}
      counts={view.counts}
      released={view.navigation.released}
      restrictedTo={view.navigation.restrictedTo}
      area="inbox"
      hideDesktopHeader
      singleKeyShortcuts={view.singleKeyShortcuts}
      onSingleKeyShortcutsChange={view.onSingleKeyShortcutsChange}
      scrollPhoneWorkspace
      {...frameProps}
    >
      {children}
    </AppFrame>
  );
}

export function InboxView(view: InboxViewProps) {
  const inheritedBase = useContext(FrameWebBase);
  return (
    <FrameWebBase.Provider value={view.webBase ?? inheritedBase}>
      <InboxContent key={view.namespaceId} {...view} />
    </FrameWebBase.Provider>
  );
}

type AcceptedAction = {
  key: string;
  row: string;
  /** The decline reason this send carries. */
  reason?: string;
  run: (() => void | Promise<void>) | (() => Promise<boolean>);
  done?: (ok: boolean) => void;
};

/** Half-written words: an answer by request, a decline reason by request and proposal. */
type Written = {
  requestId: string;
  text: string;
  proposalId?: string;
  selectedId: string | null;
  spaceId?: string;
  /** While its send or retry is open, it may still be recorded. */
  sent?: boolean;
};

function without<T>(
  map: Readonly<Record<string, T>>,
  keys: readonly string[],
): Readonly<Record<string, T>> {
  return keys.some((key) => key in map)
    ? Object.fromEntries(
        Object.entries(map).filter(([key]) => !keys.includes(key)),
      )
    : map;
}

type FoldSelection = {
  parentKey: string;
  placement: "phone" | "all" | "waiting" | "without-tabs";
  id: string;
};

function isCurrent(view: InboxViewProps) {
  return !view.status || view.status === "ready";
}

function matchesBinding(
  binding: InboxDecisionBinding | undefined,
  expected: InboxDecisionBinding,
) {
  return (
    binding?.operation === expected.operation &&
    binding.version === expected.version &&
    binding.targetId === expected.targetId
  );
}

function matchesDecision(
  view: InboxViewProps,
  id: string,
  local: InboxDecisionResult,
) {
  const server = view.outcomes[id];
  if (!server) return false;
  const held = view.heldPicks[id];
  if (!held && (!local.held || view.remoteOutcome === id)) return true;
  if (
    server.verb !== local.outcome.verb ||
    server.answer !== local.outcome.answer ||
    server.actor !== local.outcome.actor ||
    server.channel !== local.outcome.channel
  )
    return false;
  if (!held) return true;
  const undo = view.decisions?.[id]?.undo;
  return (
    held.until === local.held?.until &&
    (!local.undo || matchesBinding(undo, local.undo))
  );
}

function inboxActivities(view: InboxViewProps) {
  return [
    ...view.updates,
    ...view.resolved,
    ...(view.relayed ?? []),
    ...(view.newWork ?? []),
    ...(view.addressedActivity ? [view.addressedActivity] : []),
    ...(view.focusedActivity ? [view.focusedActivity] : []),
  ];
}

function inboxRequests(view: InboxViewProps) {
  return [
    ...view.requests,
    ...(view.alsoDecide ?? []),
    ...inboxActivities(view).flatMap(({ request }) =>
      request ? [request] : [],
    ),
  ].flatMap((request) => [request, ...(request.fold ?? [])]);
}

function recordKey(id: string, spaceId = "") {
  return `${encodeURIComponent(spaceId)}:${encodeURIComponent(id)}`;
}

function requestKey(request: Request) {
  return recordKey(request.id, request.target.spaceId);
}

function updateKey(item: Activity) {
  return item.updateId && recordKey(item.updateId, item.space);
}

function canonicalReads(view: InboxViewProps) {
  const reads = new Map<string, boolean>();
  for (const item of inboxActivities(view)) {
    const key = updateKey(item);
    if (key) reads.set(key, !view.unread.has(item.id));
  }
  return reads;
}

type LocalDecision = { requestId: string; result: InboxDecisionResult };

function inboxFacts(
  view: InboxViewProps,
  canonical: InboxViewProps,
  localDecisions: Readonly<Record<string, LocalDecision>>,
  localRead: Readonly<Record<string, boolean>>,
) {
  const outcomes = { ...view.outcomes };
  const heldPicks = { ...view.heldPicks };
  const settledChanges = { ...view.settledChanges };
  const recentOutcomes = new Set(view.recentOutcomes);
  const unread = new Set(view.unread);
  let remoteOutcome = view.remoteOutcome;
  const stale = view.status === "stale" && isCurrent(canonical);
  const readyRequests = new Set(
    stale ? inboxRequests(canonical).map(requestKey) : [],
  );
  const readyReads = stale ? canonicalReads(canonical) : undefined;
  for (const request of inboxRequests(view)) {
    const { id } = request;
    const key = requestKey(request);
    if (readyRequests.has(key)) {
      outcomes[id] = canonical.outcomes[id];
      heldPicks[id] = canonical.heldPicks[id];
      settledChanges[id] = canonical.settledChanges[id];
      if (canonical.recentOutcomes.has(id)) recentOutcomes.add(id);
      else recentOutcomes.delete(id);
      if (canonical.remoteOutcome === id) remoteOutcome = id;
      else if (remoteOutcome === id) remoteOutcome = undefined;
    }
    const local = localDecisions[key]?.result;
    if (local) {
      outcomes[id] = local.outcome;
      heldPicks[id] = local.held;
    }
  }
  for (const item of inboxActivities(view)) {
    const key = updateKey(item);
    if (!key) continue;
    const read = localRead[key] ?? readyReads?.get(key);
    if (read === undefined) continue;
    if (read) unread.delete(item.id);
    else unread.add(item.id);
  }
  return {
    outcomes,
    heldPicks,
    settledChanges,
    recentOutcomes,
    unread,
    remoteOutcome,
    readyRequests,
  };
}

function InboxContent(projection: InboxViewProps) {
  const t = useTranslations();
  const { namespaceId, navigation, phone, filters, readTime } = projection;
  const [initialRecordId] = useState(projection.selected?.id);
  const advanceAttempt = useRef<symbol>(undefined);
  const advancing = useRef(false);
  const [dismissedPane, setDismissedPane] = useState<string>();
  const [phonePosition, setPhonePosition] = useState<{
    id: string;
    label: string;
  }>();
  const [open, setOpen] = useState(projection.initiallyOpen ?? false);
  const [foldSelection, setFoldSelection] = useState<FoldSelection>();
  const [showEffects, setShowEffects] = useState(
    projection.initiallyShowEffects ?? false,
  );
  const [effectsTarget, setEffectsTarget] = useState<{
    activity: Activity;
    confirm: () => void;
  }>();
  const [closingEffects, setClosingEffects] = useState(false);
  const [discardOpen, setDiscardOpen] = useState(false);
  const effectsPresentation = phone ? "sheet" : "dialog";
  const [zones, setZones] = useState(() => [
    ...(projection.initiallyResolved && projection.resolvedFilter !== "relayed"
      ? ["resolved"]
      : []),
    ...(projection.resolvedFilter === "relayed" ? ["relayed"] : []),
    ...(projection.initiallyAlsoDecide ? ["also"] : []),
  ]);
  const [lastResolvedFilter, setLastResolvedFilter] = useState(
    projection.resolvedFilter,
  );
  if (lastResolvedFilter !== projection.resolvedFilter) {
    setLastResolvedFilter(projection.resolvedFilter);
    if (projection.resolvedFilter === "relayed" && !zones.includes("relayed"))
      setZones([...zones.filter((zone) => zone !== "resolved"), "relayed"]);
    else if (
      projection.resolvedFilter !== "relayed" &&
      zones.includes("relayed")
    )
      setZones(zones.filter((zone) => zone !== "relayed"));
  }
  const [allNew, setAllNew] = useState(false);
  const displayKey = projection.viewerId
    ? `lorebay.display.inbox.${projection.namespaceId}.${projection.viewerId}`
    : undefined;
  const subscribeDisplay = useCallback(
    (onChange: () => void) => {
      if (!displayKey) return () => undefined;
      window.addEventListener("storage", onChange);
      window.addEventListener("lorebay:display-change", onChange);
      return () => {
        window.removeEventListener("storage", onChange);
        window.removeEventListener("lorebay:display-change", onChange);
      };
    },
    [displayKey],
  );
  const storedDisplay = useSyncExternalStore(
    subscribeDisplay,
    () => {
      if (!displayKey) return null;
      try {
        return window.localStorage.getItem(displayKey);
      } catch {
        return null;
      }
    },
    () => null,
  );
  const [memoryDisplay, setMemoryDisplay] = useState<{
    key?: string;
    value: InboxDisplayChoice;
  }>({ key: undefined, value: defaultInboxDisplay });
  const memoryFallback =
    memoryDisplay.key === displayKey ? memoryDisplay.value : undefined;
  let displayChoice: InboxDisplayChoice = memoryFallback ?? defaultInboxDisplay;
  if (!memoryFallback && storedDisplay) {
    try {
      const parsed: unknown = JSON.parse(storedDisplay);
      if (parsed && typeof parsed === "object") {
        const record = parsed as Partial<
          Record<keyof InboxDisplayChoice, unknown>
        >;
        displayChoice = {
          space: Boolean(record.space),
          kind: Boolean(record.kind),
          age: Boolean(record.age),
        };
      }
    } catch {
      displayChoice = defaultInboxDisplay;
    }
  }
  function updateDisplay(next: InboxDisplayChoice) {
    if (!displayKey || typeof window === "undefined") {
      setMemoryDisplay({ key: displayKey, value: next });
      return;
    }
    try {
      window.localStorage.setItem(displayKey, JSON.stringify(next));
      if (memoryDisplay.key === displayKey) {
        setMemoryDisplay({ key: undefined, value: defaultInboxDisplay });
      }
      window.dispatchEvent(new Event("lorebay:display-change"));
    } catch {
      setMemoryDisplay({ key: displayKey, value: next });
    }
  }
  const [viewed, setViewed] = useState<
    Readonly<Record<string, readonly string[]>>
  >({});
  // Half-written words outlive the record, which Back closes.
  const [written, setWritten] = useState<Readonly<Record<string, Written>>>({});
  const [writtenTitles, setWrittenTitles] = useState<
    Readonly<Record<string, string>>
  >({});
  const forgetDraft = useForgetKeptDraft();
  const [sentDrafts, setSentDrafts] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const dropWritten = (...keys: string[]) => {
    setWritten((prior) => without(prior, keys));
    setWrittenTitles((prior) => without(prior, keys));
  };
  const [lastClosed, setLastClosed] = useState(projection.closed);
  const previousClosedId = useRef(projection.closed?.id);
  if (lastClosed?.id !== projection.closed?.id) {
    setLastClosed(projection.closed);
    if (lastClosed) {
      setWritten((prior) => without(prior, [lastClosed.id]));
      setWrittenTitles((prior) => without(prior, [lastClosed.id]));
    }
  }
  useEffect(() => {
    const before = previousClosedId.current;
    previousClosedId.current = projection.closed?.id;
    if (before && before !== projection.closed?.id) forgetDraft(before);
  }, [projection.closed?.id, forgetDraft]);
  const [cues, setCues] = useState<ReadonlySet<string>>(() => new Set());
  const [phoneMoreEl, setPhoneMoreEl] = useState<HTMLElement | null>(null);
  const queueList = useRef<HTMLDivElement>(null);
  const allList = useRef<HTMLDivElement>(null);
  const detail = useRef<HTMLDivElement>(null);
  const answerScope = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const paneInstance = useRef<symbol>(undefined);
  const foldFocus = useRef<{
    pane: FoldSelection;
    selection?: FoldSelection;
  }>(undefined);
  const previousNavigation = useRef<readonly InboxSelection[]>([]);
  const openOrder = useRef<{
    id: string;
    order: readonly InboxSelection[];
  }>(undefined);
  const pagedRows = useRef<ReadonlySet<string>>(undefined);
  const base = useContext(FrameWebBase);
  const active = useRef(false);
  const accepted = useRef<AcceptedAction[]>([]);
  const pending = useRef(new Set<string>());
  const [busy, setBusy] = useState<ReadonlySet<string>>(() => new Set());
  const [errors, setErrors] = useState<
    Readonly<Record<string, "saveFailedRetry">>
  >({});
  const [localDecisions, setLocalDecisions] = useState<
    Readonly<Record<string, LocalDecision>>
  >({});
  const [localRead, setLocalRead] = useState<Readonly<Record<string, boolean>>>(
    {},
  );
  const [canonical, setCanonical] = useState(projection);
  const latest = useRef(projection);
  const committedReady = useRef(projection);

  const available = isCurrent(projection);
  if (available && canonical !== projection) {
    setCanonical(projection);
    const currentRequests = new Set(inboxRequests(projection).map(requestKey));
    const currentReads = canonicalReads(projection);
    setLocalDecisions(
      Object.fromEntries(
        Object.entries(localDecisions).filter(
          ([key, { requestId, result }]) =>
            !currentRequests.has(key) ||
            !matchesDecision(projection, requestId, result),
        ),
      ),
    );
    setLocalRead(
      Object.fromEntries(
        Object.entries(localRead).filter(
          ([key, read]) => currentReads.get(key) !== read,
        ),
      ),
    );
  }
  const allTab = projection.allTab ?? true;
  const tab = allTab ? projection.tab : "waiting";
  const { readyRequests, ...facts } = inboxFacts(
    projection,
    canonical,
    localDecisions,
    localRead,
  );
  const { outcomes, heldPicks, unread, recentOutcomes } = facts;
  const holdDraft = Object.values(written).some(
    ({ text, requestId }) => text !== "" && requestId !== projection.closed?.id,
  );
  useDraftMoveHold(holdDraft);
  useEffect(() => {
    if (!holdDraft) return;
    const ask = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener("beforeunload", ask);
    return () => {
      window.removeEventListener("beforeunload", ask);
    };
  }, [holdDraft]);
  // Only a send accepted from this page clears its draft.
  const sentHere = (id: string) =>
    sentDrafts.has(id) ||
    Object.values(localDecisions).some((entry) => entry.requestId === id);
  const spent = Object.keys(written).filter(
    (id) => written[id]?.text && sentHere(id) && !heldPicks[id],
  );
  if (spent.length) dropWritten(...spent);
  const sendOpen = (requestId: string, proposalId: string) =>
    busy.has(viewStateKey(requestId, proposalId)) ||
    projection.lostReplies?.has(requestId);
  const declineReasons = ({
    id: requestId,
    target: { spaceId },
  }: Request): DeclineReasons => ({
    entries: Object.entries(written).flatMap(
      ([key, { proposalId, selectedId, text, sent, ...entry }]) =>
        proposalId && entry.requestId === requestId
          ? [
              {
                proposalId,
                title: writtenTitles[key] ?? "",
                value: { selectedId, text },
                pending: sent && Boolean(sendOpen(requestId, proposalId)),
              },
            ]
          : [],
    ),
    set: (proposalId, value, title) => {
      const key = viewStateKey(requestId, proposalId);
      if (!value.text && !value.selectedId) {
        dropWritten(key);
        return;
      }
      // Typing picks the record, so a closing request says so before another takes its place.
      if (!written[key] && projection.selected?.id === requestId)
        projection.onSelect(projection.selected);
      setWritten((prior) => ({
        ...prior,
        [key]: { ...value, requestId, proposalId, spaceId },
      }));
      setWrittenTitles((prior) => ({ ...prior, [key]: title }));
    },
    clear: (proposalId) => {
      dropWritten(viewStateKey(requestId, proposalId));
    },
  });
  const orgActor: KindActor | undefined =
    projection.org ??
    (projection.frame && {
      name: projection.frame.namespace.name,
      initial: projection.frame.namespace.initial,
      type: "org",
      logo: projection.frame.namespace.logo,
    });
  const emptyTitle = inboxEmptyTitle(
    t,
    orgActor?.name,
    projection.joinWaitsOn?.name,
  );
  const view: InboxViewProps = {
    ...projection,
    ...facts,
    org: orgActor,
    tab,
    errors: Object.fromEntries(
      Object.entries({
        ...Object.fromEntries(
          Object.entries(errors).map(([id]) => [
            id,
            t("web.catchUp.inbox.saveFailedRetry"),
          ]),
        ),
        ...projection.errors,
      }).filter(
        ([id]) =>
          id !== projection.recordDialog?.id &&
          (projection.errors?.[id] !== undefined ||
            !projection.writeRetries?.some((retry) => retry.id === id)),
      ),
    ),
    writeRetries: projection.writeRetries?.map((retry) => ({
      ...retry,
      run: () => {
        dropError(retry.id);
        retry.run();
      },
    })),
  };

  const flush = useCallback(function flushAccepted() {
    for (const action of accepted.current.splice(0)) {
      async function run() {
        let ok = false;
        try {
          ok = (await action.run()) !== false;
        } catch {
          if (active.current)
            setErrors((previous) => ({
              ...previous,
              [action.row]: "saveFailedRetry",
            }));
        } finally {
          pending.current.delete(action.key);
          action.done?.(ok);
          setBusy(
            (previous) =>
              new Set(
                [...previous].filter(
                  (key) => key !== action.key && key !== action.reason,
                ),
              ),
          );
          flushAccepted();
        }
      }
      void run();
    }
  }, []);

  useLayoutEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
      flush();
    };
  }, [flush]);

  useLayoutEffect(() => {
    latest.current = projection;
    if (available) committedReady.current = projection;
    else flush();
  }, [available, projection, flush]);

  function dropError(row: string) {
    setErrors((previous) =>
      Object.fromEntries(Object.entries(previous).filter(([id]) => id !== row)),
    );
  }

  function accept(action: AcceptedAction) {
    if (pending.current.has(action.key)) return false;
    pending.current.add(action.key);
    accepted.current.push(action);
    setBusy(
      (previous) =>
        new Set([...previous, action.key, action.reason ?? action.key]),
    );
    dropError(action.row);
    queueMicrotask(flush);
    return true;
  }

  const requests = view.requests;
  function isPending(request: Request) {
    return requestWaits(request, outcomes, heldPicks);
  }
  const hasRecent = (request: Request) =>
    recentOutcomes.has(request.id) ||
    request.fold?.some(({ id }) => recentOutcomes.has(id));
  const rows = requests.filter(
    (request) =>
      isPending(request) ||
      hasRecent(request) ||
      view.remoteOutcome === request.id ||
      !!localDecisions[requestKey(request)],
  );
  const also = (view.alsoDecide ?? []).filter(
    (request) =>
      (isPending(request) && !view.unavailable?.[request.id]) ||
      hasRecent(request),
  );
  const resolved = view.resolved;
  const resolvedToday = resolved.filter(
    (item) =>
      item.request &&
      !also.some(({ id }) => id === item.id) &&
      item.id !== view.remoteOutcome &&
      !heldPicks[item.id] &&
      !recentOutcomes.has(item.id),
  );
  const resolvedRows =
    view.resolvedFilter === "relayed" ? (view.relayed ?? []) : resolvedToday;
  const activities = view.updates;
  const allRows = activities.map((item) => {
    const outcome = item.request && outcomes[item.request.id];
    return outcome && item.waiting
      ? {
          ...item,
          waiting: false,
          outcomeVerb: outcome.verb,
          outcomeState: undefined,
          state:
            outcome.rich ??
            outcome.message ??
            (outcome.answer
              ? t("web.catchUp.inbox.outcomePair", {
                  verb: verbLabel(t, outcome.verb),
                  answer: outcome.answer,
                })
              : verbLabel(t, outcome.verb)),
        }
      : item;
  });

  const displayedWaitingRows = [
    ...rows.filter((row) => Boolean(row.blocking)),
    ...rows.filter((row) => !row.blocking),
  ];
  const waitingOrder: InboxSelection[] = [
    ...displayedWaitingRows.map(({ id }) => ({
      id,
      section: "queue" as const,
    })),
    ...also.map(({ id }) => ({ id, section: "queue" as const })),
    ...resolvedRows.map(({ id }) => ({ id, section: "resolved" as const })),
  ];
  const linkedNext =
    tab === "waiting" && view.linkedClosed
      ? displayedWaitingRows.find(canAdvance)
      : undefined;
  const rowNavigation: InboxSelection[] =
    tab === "all"
      ? allRows.map(({ id }) => ({ id, section: "all" }))
      : waitingOrder.filter(({ id, section }) =>
          section === "resolved"
            ? zones.includes("resolved") || zones.includes("relayed")
            : !also.some((request) => request.id === id) ||
              zones.includes("also"),
        );
  const selectedId =
    (view.selected?.section === "all") === (tab === "all")
      ? view.selected?.id
      : undefined;
  const focused =
    view.focusedActivity?.id === selectedId ? view.focusedActivity : undefined;
  const selectedRow =
    rows.find(({ id }) => id === selectedId) ??
    also.find(({ id }) => id === selectedId);
  const picked = selectedRow
    ? undefined
    : ((open && view.resolvedFilter !== "relayed"
        ? resolved
        : resolvedRows
      ).find(({ id }) => id === selectedId) ??
      (tab === "waiting" &&
      view.resolvedFilter === "relayed" &&
      (open ||
        view.selected?.section === "queue" ||
        view.closed?.id === selectedId)
        ? resolved.find(({ id }) => id === selectedId)
        : undefined) ??
      (tab === "waiting" &&
      focused &&
      (focused.request || view.resolvedFilter === "relayed") &&
      !isOpenRequest(focused)
        ? focused
        : undefined));
  const keptRequest =
    open && selectedId
      ? (requests.find(({ id }) => id === selectedId) ??
        also.find(({ id }) => id === selectedId))
      : undefined;
  const paneDismissed =
    dismissedPane !== undefined && selectedId === dismissedPane;
  const queueRecord =
    view.linkedClosed || paneDismissed
      ? undefined
      : picked
        ? picked.request
        : (selectedRow ?? keptRequest ?? focused?.request ?? rows[0]);
  const pickedAlso = Boolean(
    !phone && queueRecord && also.some(({ id }) => id === queueRecord.id),
  );
  const closed = view.receipt?.closed ? view.receipt.row : undefined;
  const closeRecord = useEffectEvent(() => {
    setOpen(false);
    requestAnimationFrame(() => heading.current?.focus());
  });
  useLayoutEffect(() => {
    if (!closed) return;
    const frame = requestAnimationFrame(closeRecord);
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [closed]);

  const addressed = view.addressedActivity;
  const keptActivity =
    (open ? activities : allRows).find(({ id }) => id === selectedId) ??
    focused ??
    (open && addressed?.id === selectedId ? addressed : undefined);
  const allRecord = keptActivity ?? allRows[0];
  const activeAll =
    view.linkedClosed || allRecord?.id === dismissedPane
      ? undefined
      : allRecord;
  const vanished =
    open &&
    selectedId &&
    !(tab === "all"
      ? keptActivity
      : (selectedRow ??
        picked ??
        keptRequest ??
        (view.resolvedFilter === "relayed" && focused && !isOpenRequest(focused)
          ? focused
          : focused?.request)))
      ? selectedId
      : undefined;
  const current = tab === "all" ? activeAll?.request : queueRecord;
  const activity = tab === "all" ? activeAll : picked;
  const currentId = activity?.id ?? current?.id;
  const selectedOutcome = currentId ? outcomes[currentId] : undefined;
  const phonePane =
    phone && open && !vanished && !showEffects && !closingEffects;
  const centeredEnd =
    (!phone || phonePane) &&
    Boolean(
      current &&
      (view.closed?.id === current.id ||
        ((current.kind === "Question" ||
          (current.kind === "Approval" && !current.review)) &&
          (selectedOutcome?.verb === "Withdrawn" ||
            selectedOutcome?.verb === "Out of date" ||
            (selectedOutcome?.byReader === false &&
              !activity?.receipt?.takeBack)))),
    );
  const paneKey = view.editor?.id === currentId ? view.editor?.key : currentId;
  const panePlacement = phone ? "phone" : allTab ? tab : "without-tabs";
  const loading = view.status === "loading";
  const listError = view.status === "list-error";
  const offlineUnloaded = view.offline && (loading || listError);
  const listVisible = !listError && !loading && !phonePane;
  const recordVisible =
    view.status !== "no-access" &&
    !offlineUnloaded &&
    (phone ? phonePane : listVisible);
  const activeFold =
    foldSelection &&
    recordVisible &&
    foldSelection.parentKey === paneKey &&
    foldSelection.placement === panePlacement
      ? foldSelection
      : undefined;
  if (foldSelection && !activeFold) setFoldSelection(undefined);
  const foldChild = current?.fold?.find(({ id }) => id === activeFold?.id);
  const paneRequest = foldChild ?? current;
  useKeptEntries("written", written, setWritten, paneRequest?.id);
  const paneRecordId =
    recordVisible && !paneRequest?.fold
      ? (paneRequest?.id ?? activity?.id)
      : undefined;
  const initialRecord = currentId === initialRecordId;
  const paneFocus = initialRecord
    ? view.initialDecisionForm !== undefined || view.initialKnowledgeDecline
      ? "[data-decision-reason] :is(button, textarea)"
      : view.initialWriteAnswer
        ? "[data-answer-editor]"
        : undefined
    : undefined;

  // A reopened record can share its key with the pane that submitted a hand-off.
  useLayoutEffect(() => {
    paneInstance.current = recordVisible ? Symbol() : undefined;
    return () => {
      paneInstance.current = undefined;
    };
  }, [recordVisible, paneKey, panePlacement, activeFold, foldChild?.id]);

  useLayoutEffect(() => {
    const requested = foldFocus.current;
    foldFocus.current = undefined;
    if (
      recordVisible &&
      requested &&
      requested.pane.parentKey === paneKey &&
      requested.pane.placement === panePlacement &&
      requested.selection === activeFold
    )
      detail.current
        ?.querySelector<HTMLElement>("[data-pane-heading]")
        ?.focus();
  }, [activeFold, paneKey, panePlacement, recordVisible]);

  useLayoutEffect(() => {
    const lookup =
      view.scrollTo &&
      {
        older: "[data-older]",
        resolved: "[data-resolved]",
        also: "[data-also]",
      }[view.scrollTo];
    if (!lookup) return;
    const frame = requestAnimationFrame(() =>
      (allList.current ?? queueList.current)
        ?.querySelector(lookup)
        ?.scrollIntoView({ block: "nearest" }),
    );
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [view.scrollTo]);

  function focusPane() {
    requestAnimationFrame(() =>
      detail.current
        ?.querySelector<HTMLElement>("[data-pane-heading]")
        ?.focus(),
    );
  }

  function rowElement(id: string) {
    const list = tab === "all" ? allList.current : queueList.current;
    return list?.querySelector<HTMLElement>(
      `[data-queue-row="${CSS.escape(id)}"], [data-all-row="${CSS.escape(id)}"]`,
    );
  }

  function focusRow(id: string) {
    requestAnimationFrame(() => (rowElement(id) ?? heading.current)?.focus());
  }

  // The counted queue loses its footer at the end, so focus needs a place in the list.
  const focusLoadedRow = useEffectEvent((before: ReadonlySet<string>) => {
    if (document.activeElement !== document.body) return;
    const loaded = rows.find(({ id }) => !before.has(id)) ?? rows.at(-1);
    const row = loaded && rowElement(loaded.id);
    (row ?? heading.current)?.focus();
  });

  useLayoutEffect(() => {
    if (tab === "waiting" && view.older === "loading") return;
    const before = pagedRows.current;
    pagedRows.current = undefined;
    if (before && view.older === "done" && tab === "waiting")
      focusLoadedRow(before);
  }, [view.older, tab]);

  const recoverSelection = useEffectEvent((index: number) => {
    setOpen(false);
    if (!phone) {
      const target =
        rowNavigation[Math.min(Math.max(0, index), rowNavigation.length - 1)];
      if (target) {
        view.onSelect(target);
        focusRow(target.id);
        return;
      }
    }
    requestAnimationFrame(() => heading.current?.focus());
  });

  useLayoutEffect(() => {
    if (!vanished) previousNavigation.current = rowNavigation;
  });

  useLayoutEffect(() => {
    if (
      tab === "waiting" &&
      currentId !== undefined &&
      rowNavigation.some(
        (row) => row.id === currentId && row.section === "queue",
      )
    ) {
      openOrder.current = { id: currentId, order: rowNavigation };
    } else if (tab !== "waiting" || openOrder.current?.id !== currentId) {
      openOrder.current = undefined;
    }
  });

  useLayoutEffect(() => {
    if (!vanished) return;
    const index = previousNavigation.current.findIndex(
      (row) => row.id === vanished,
    );
    const frame = requestAnimationFrame(() => {
      recoverSelection(index);
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [vanished]);

  function endClosed(keepId?: string) {
    if (!view.closed || view.closed.id === keepId) return;
    dropWritten(view.closed.id);
    forgetDraft(view.closed.id);
  }

  function pick(
    id: string,
    section: InboxSelection["section"],
    keyboard: boolean,
  ) {
    advanceAttempt.current = undefined;
    setDismissedPane(undefined);
    setPhonePosition(undefined);
    endClosed(id);
    view.onSelect({ id, section });
    setOpen(true);
    if (keyboard) {
      setCues(new Set());
      focusPane();
    }
  }

  function canAdvance(request: Request): boolean {
    return (
      isPending(request) &&
      !heldPicks[request.id] &&
      (!request.fold || request.fold.some(canAdvance))
    );
  }

  function advanceAvailable(row: InboxSelection, excludeId: string) {
    if (row.id === excludeId) return false;
    const item = allRows.find((item) => item.id === row.id);
    const request =
      row.section === "all"
        ? item && isOpenRequest(item) && item.request
        : row.section === "queue"
          ? (rows.find((request) => request.id === row.id) ??
            also.find(({ id }) => id === row.id))
          : undefined;
    return request && canAdvance(request);
  }

  function nextWaitingTarget(id: string, wrap: boolean) {
    const position = rowNavigation.findIndex(
      (row) => row.id === id && row.section !== "resolved",
    );
    return (
      rowNavigation
        .slice(position + 1)
        .find((row) => advanceAvailable(row, id)) ??
      (wrap
        ? rowNavigation
            .slice(0, Math.max(0, position))
            .findLast((row) => advanceAvailable(row, id))
        : undefined)
    );
  }

  const filterKey = JSON.stringify(view.filters);
  useLayoutEffect(() => {
    return () => {
      advanceAttempt.current = undefined;
    };
  }, [tab, currentId, open, filterKey]);

  async function next(id: string, wrap = true) {
    if (advancing.current) return;
    const attempt = Symbol();
    advanceAttempt.current = attempt;
    let remaining = nextWaitingTarget(id, false);
    if (!remaining && view.onLoadNextWaiting) {
      advancing.current = true;
      const loadedId = await view.onLoadNextWaiting().finally(() => {
        advancing.current = false;
      });
      if (attempt !== advanceAttempt.current || loadedId === undefined) return;
      if (loadedId) remaining = { id: loadedId, section: "queue" };
    }
    remaining ??= wrap ? nextWaitingTarget(id, true) : undefined;
    if (remaining) {
      view.onLeaveOutcome(id);
      pick(remaining.id, remaining.section, true);
    } else if (wrap) {
      view.onLeaveOutcome(id);
      setDismissedPane(id);
      closePane(id);
    }
  }

  function decide(
    request: Request,
    binding: InboxDecisionBinding,
    answer: string,
    pointer?: boolean,
    details?: DecisionDetails,
    willHold = Boolean(details?.pickedOptionId),
  ) {
    if (view.canDecide && !view.canDecide(request))
      return Promise.resolve(false);
    if (view.unavailable?.[request.id] || (view.offline && !willHold))
      return Promise.resolve(false);
    const subject = requestSubject(namespaceId, request, binding);
    const key = requestKey(request);
    const action = { ...binding };
    const send = view.onDecision;
    const draftKey =
      action.operation === "decline_knowledge" && action.targetId
        ? viewStateKey(request.id, action.targetId)
        : undefined;
    const words = draftKey ? written[draftKey] : undefined;
    const reason =
      words &&
      words.text.trim() === details?.reasonText?.trim() &&
      words.selectedId === (details.reasonChoice ?? null)
        ? draftKey
        : undefined;
    const sent = reason
      ? {
          ...details,
          onRecorded: () => {
            setWritten((prior) =>
              prior[reason]?.text.trim() === words?.text.trim() &&
              prior[reason]?.selectedId === words?.selectedId
                ? without(prior, [reason])
                : prior,
            );
          },
        }
      : details;
    const { promise, resolve } = Promise.withResolvers<boolean>();
    const queued = accept({
      key: `decision:${subject.id}`,
      row: subject.id,
      reason,
      done: resolve,
      run: async () => {
        const result = await send(subject, action, answer, sent);
        if (!active.current || !result) return false;
        if (
          action.operation === "approve_knowledge" ||
          action.operation === "decline_knowledge" ||
          action.operation === "dismiss_knowledge"
        )
          return true;
        if (
          !willHold &&
          action.operation !== "approve_request" &&
          action.operation !== "decline_request"
        )
          forgetDraft(request.recordId ?? request.id);
        if (!willHold && action.operation === "answer_request") {
          dropWritten(subject.id);
          setSentDrafts((prior) => new Set(prior).add(subject.id));
        }
        if (
          result !== true &&
          (!isCurrent(committedReady.current) ||
            !inboxRequests(committedReady.current).some(
              (item) => requestKey(item) === key,
            ) ||
            !matchesDecision(committedReady.current, subject.id, result))
        ) {
          setLocalDecisions((previous) => ({
            ...previous,
            [key]: { requestId: request.id, result },
          }));
        }
        if (pointer && !phone && tab === "waiting") {
          setCues(
            (prior) =>
              new Set(
                [...prior]
                  .filter((id) => recentOutcomes.has(id))
                  .concat(subject.id),
              ),
          );
        }
        return true;
      },
    });
    if (!queued) resolve(false);
    else if (reason)
      setWritten((prior) => {
        const entry = prior[reason];
        return entry ? { ...prior, [reason]: { ...entry, sent: true } } : prior;
      });
    return promise;
  }

  function undo(request: Request) {
    const { id } = request;
    const key = requestKey(request);
    const local = localDecisions[key]?.result;
    const binding = local?.undo ?? view.decisions?.[id]?.undo;
    const held = heldPicks[id];
    if (!binding || !held) return;
    const carried = !local && readyRequests.has(key);
    if (
      !local?.undo &&
      (carried || held.until !== projection.heldPicks[id]?.until)
    ) {
      if (
        held.until !== canonical.heldPicks[id]?.until ||
        !matchesBinding(canonical.decisions?.[id]?.undo, binding)
      )
        return;
    }
    return () => {
      const subject = requestSubject(namespaceId, request, binding);
      const action = { ...binding };
      if (view.lostReplies?.has(request.id)) return;
      const send = view.onUndo;
      accept({
        key: `undo:${id}`,
        row: id,
        run: async () => {
          if ((await send(subject, action)) === false) return false;
          if (active.current)
            setLocalDecisions((previous) =>
              Object.fromEntries(
                Object.entries(previous).filter(([receipt]) => receipt !== key),
              ),
            );
          return true;
        },
      });
      setCues((prior) => new Set([...prior].filter((item) => item !== id)));
      focusAfterUndo(id);
    };
  }

  function takeBack(item: Activity, undoing = false) {
    const binding = undoing
      ? item.receipt?.undoTakeBack
      : item.receipt?.takeBack;
    const callback = undoing ? view.onUndoTakeBack : view.onTakeBack;
    if (!binding || !callback || view.lostReplies?.has(item.id)) return;
    const subject = { namespaceId, id: item.id, spaceId: item.space };
    const action = { ...binding };
    return () => {
      accept({
        key: `take-back:${item.receiptKey ?? item.id}`,
        row: item.id,
        run: () => callback(subject, action),
      });
      if (undoing) focusAfterUndo(item.id);
    };
  }

  function readChange(item: Activity, read: boolean) {
    const key = updateKey(item);
    if (!item.updateId || !key) return;
    const subject: InboxSubject = {
      namespaceId,
      id: item.updateId,
      spaceId: item.space,
    };
    const send = view.onReadChange;
    accept({
      key: `read:${subject.id}`,
      row: item.id,
      run: async () => {
        await send(subject, read);
        if (
          active.current &&
          (!isCurrent(committedReady.current) ||
            canonicalReads(committedReady.current).get(key) !== read)
        ) {
          setLocalRead((previous) => ({ ...previous, [key]: read }));
        }
      },
    });
  }

  function writeManagement(
    request: Request,
    intent: "transfer" | "later",
    choice: string,
    reason?: string,
    done?: () => void,
  ) {
    const subject = requestSubject(namespaceId, request);
    const send = intent === "transfer" ? view.onTransfer : view.onAnswerLater;
    if (!send) return;
    const origin = paneInstance.current;
    accept({
      key: `manage:${subject.id}`,
      row: subject.id,
      run: async () => {
        await send(subject, choice, reason ?? "");
        if (
          origin &&
          paneInstance.current === origin &&
          latest.current.selected?.id === view.selected?.id
        )
          done?.();
      },
    });
  }

  function markAllRead() {
    if (!view.markThrough) return;
    const subject: InboxSubject = { namespaceId, id: view.markThrough };
    const send = view.onMarkAllRead;
    accept({ key: "mark-all", row: "mark-all", run: () => send(subject) });
  }

  function focusAfterUndo(id: string) {
    if (phone && open) focusPane();
    else if (current?.fold?.some((child) => child.id === id)) {
      requestAnimationFrame(() => {
        const row = detail.current?.querySelector<HTMLElement>(
          `[data-queue-row="${CSS.escape(id)}"]`,
        );
        (
          row ??
          detail.current?.querySelector<HTMLElement>("[data-pane-heading]")
        )?.focus();
      });
    } else focusRow(id);
  }

  function onInboxKey(key: string) {
    if (key === "Enter") {
      if (!detail.current || detail.current.contains(document.activeElement))
        return false;
      focusPane();
      return true;
    }
    if (key !== "j" && key !== "k") return false;
    const index = rowNavigation.findIndex(({ id }) => id === currentId);
    let target;
    if (index < 0 && currentId) {
      const remembered =
        tab === "waiting" && openOrder.current?.id === currentId
          ? openOrder.current.order
          : undefined;
      const fullOrder =
        remembered ?? (tab === "all" ? activities : waitingOrder);
      const position = fullOrder.findIndex(({ id }) => id === currentId);
      if (position >= 0) {
        const neighbor = (direction: "j" | "k") => {
          const around =
            direction === "j"
              ? fullOrder.slice(position + 1)
              : fullOrder.slice(0, position);
          const ids = new Set(around.map(({ id }) => id));
          return direction === "j"
            ? rowNavigation.find(({ id }) => ids.has(id))
            : rowNavigation.findLast(({ id }) => ids.has(id));
        };
        target =
          neighbor(key) ??
          (remembered
            ? (neighbor(key === "j" ? "k" : "j") ?? rowNavigation[0])
            : undefined);
        if (!target) return true;
      }
    }
    const newIndex = listStep(index, key, rowNavigation.length);
    target ??= rowNavigation[newIndex];
    if (!target) return false;
    endClosed(target.id);
    setCues(new Set());
    view.onSelect(target);
    focusRow(target.id);
    return true;
  }

  const registerInboxKey = useContext(FrameInboxKey);
  const latestInboxKey = useRef(onInboxKey);
  useEffect(() => {
    latestInboxKey.current = onInboxKey;
  });
  useEffect(() => {
    if (view.frame || !registerInboxKey) return;
    return registerInboxKey((key) => latestInboxKey.current(key));
  }, [registerInboxKey, view.frame]);

  function closePane(id: string) {
    advanceAttempt.current = undefined;
    if (view.closed?.id === id) {
      endClosed();
      view.onCloseClosed?.(id);
    }
    setOpen(false);
    focusRow(id);
  }

  useBackStep((phone && open) || holdDraft, true, () => {
    if (phone && open) {
      if (currentId) closePane(currentId);
      else setOpen(false);
      return view.closed?.id === currentId
        ? Object.values(written).some(
            (entry) => entry.text !== "" && entry.requestId !== currentId,
          )
        : holdDraft;
    }
    setDiscardOpen(true);
    return true;
  });

  function closeEffects() {
    setClosingEffects(fadesConfirmation(effectsPresentation));
    setShowEffects(false);
    setEffectsTarget(undefined);
  }

  function viewEffects() {
    if (!activity?.receipt?.effect) return;
    const confirm = takeBack(activity);
    if (!confirm) return;
    setEffectsTarget({ activity, confirm });
    setShowEffects(true);
  }
  const effects =
    effectsTarget?.activity ??
    (activity?.receipt?.effect && activity.receipt.takeBack && view.onTakeBack
      ? activity
      : undefined);

  const positionRows =
    tab === "waiting"
      ? displayedWaitingRows
          .filter((row) => isPending(row))
          .map(({ id }) => ({ id, section: "queue" as const }))
      : [];
  const navIndex =
    currentId !== undefined
      ? positionRows.findIndex(({ id }) => id === currentId)
      : -1;
  const navTotal =
    tab === "waiting" ? Math.max(view.count, positionRows.length) : 0;
  const cardTotal =
    current && navIndex >= 0 && navTotal > 0 ? navTotal : undefined;
  const cardPosition =
    cardTotal !== undefined
      ? {
          index: navIndex,
          total: cardTotal,
          onPrevious:
            navIndex > 0
              ? () => {
                  const prev = positionRows[navIndex - 1];
                  if (prev) pick(prev.id, prev.section, true);
                }
              : undefined,
          onNext:
            navIndex + 1 < positionRows.length
              ? () => {
                  const nextRow = positionRows[navIndex + 1];
                  if (nextRow) pick(nextRow.id, nextRow.section, true);
                }
              : view.onLoadNextWaiting
                ? () => {
                    if (current) void next(current.id, false);
                  }
                : undefined,
        }
      : undefined;
  const positionLabel =
    cardTotal !== undefined
      ? t("web.catchUp.inbox.position", {
          index: navIndex + 1,
          total: cardTotal,
        })
      : undefined;
  if (
    phone &&
    phonePane &&
    currentId &&
    positionLabel &&
    (currentId !== phonePosition?.id || positionLabel !== phonePosition.label)
  ) {
    setPhonePosition({ id: currentId, label: positionLabel });
  }
  const canShowNextWaiting = tab === "waiting" && current;
  const onNextWaiting = canShowNextWaiting
    ? () => {
        void next(current.id);
      }
    : undefined;
  const nextWaitingRow = canShowNextWaiting
    ? nextWaitingTarget(current.id, !view.onLoadNextWaiting)
    : undefined;
  const hasNextWaiting = canShowNextWaiting
    ? Boolean(nextWaitingRow || view.onLoadNextWaiting)
    : undefined;
  const nextWaitingTitle =
    rows.find(({ id }) => id === nextWaitingRow?.id)?.question ??
    also.find(({ id }) => id === nextWaitingRow?.id)?.question;
  const content = (current || activity) && (
    <InboxRecord
      key={paneKey}
      cardPosition={cardPosition}
      onNextWaiting={onNextWaiting}
      hasNextWaiting={hasNextWaiting}
      nextWaitingTitle={nextWaitingTitle}
      phoneMoreTarget={phone ? phoneMoreEl : null}
      inSplit={!phone}
      view={{
        ...view,
        initiallyManage: initialRecord ? view.initiallyManage : undefined,
        initiallyMenu: initialRecord ? view.initiallyMenu : undefined,
        initialDecisionForm: initialRecord
          ? view.initialDecisionForm
          : undefined,
        initialKnowledgeDecline: initialRecord
          ? view.initialKnowledgeDecline
          : undefined,
        initialWriteAnswer: initialRecord ? view.initialWriteAnswer : undefined,
      }}
      request={current}
      activity={activity}
      foldChild={foldChild}
      onFoldChildChange={(id) => {
        if (id && paneKey) {
          const selection: FoldSelection = {
            parentKey: paneKey,
            placement: panePlacement,
            id,
          };
          foldFocus.current = { pane: selection, selection };
          setFoldSelection(selection);
        } else if (activeFold) {
          foldFocus.current = { pane: activeFold };
          setFoldSelection((previous) =>
            previous === activeFold ? undefined : previous,
          );
        }
      }}
      answerScope={phone ? detail : answerScope}
      focusPane={focusPane}
      written={written}
      declineReasons={declineReasons}
      answerSent={Boolean(
        paneRequest && sentHere(paneRequest.id) && !heldPicks[paneRequest.id],
      )}
      onWrite={(id, text) => {
        if (
          text &&
          !written[id] &&
          (projection.selected?.id === id ||
            (!projection.selected && current?.id === id))
        )
          projection.onSelect(
            projection.selected ?? {
              id,
              section: tab === "all" ? "all" : "queue",
            },
          );
        const source =
          current?.id === id
            ? current
            : current?.fold?.find((child) => child.id === id);
        setWritten((prior) => ({
          ...prior,
          [id]: {
            requestId: id,
            selectedId: null,
            text,
            spaceId: source?.target.spaceId,
          },
        }));
        if (text.trim() && source) {
          const label = requestWords(t, source);
          if (label)
            setWrittenTitles((prior) =>
              prior[id] === label ? prior : { ...prior, [id]: label },
            );
        } else if (!text) dropWritten(id);
      }}
      viewed={viewed}
      onView={(id, changes) => {
        setViewed((prior) => {
          const merged = [...new Set([...(prior[id] ?? []), ...changes])];
          return merged.length === prior[id]?.length
            ? prior
            : { ...prior, [id]: merged };
        });
      }}
      undo={undo}
      takeBack={takeBack}
      readChange={readChange}
      busy={busy}
      next={(id) => {
        void next(id);
      }}
      decide={decide}
      showEffects={viewEffects}
      writeManagement={writeManagement}
    />
  );
  const problem = listError ? (
    <PageListState
      title={t("web.catchUp.inbox.loadFailedTitle")}
      line={t("web.catchUp.inbox.loadFailedLine")}
      pose="error"
      action={{
        label: t("web.catchUp.inbox.tryAgain"),
        onClick: () => {
          heading.current?.focus();
          view.onRetry("list");
        },
      }}
    />
  ) : undefined;
  const hasFilters = Object.values(filters).some((values) => values.length);
  const controls = (
    <InboxControls
      view={view}
      display={displayChoice}
      onDisplayChange={updateDisplay}
      onMarkAllRead={
        !loading && view.markThrough && unread.size > 0
          ? markAllRead
          : undefined
      }
    />
  );
  const skeleton = (
    <div className={css.split}>
      {tab === "all" ? <LoadingActivity /> : <LoadingRows rows={rows} />}
      {!phone && <LoadingPane />}
    </div>
  );
  const backHref = allowedRouteHref(
    base,
    navigation,
    view.backHref ?? basedRouteHref(base, "inbox"),
    "inbox",
    { selectNamespace: true },
  );
  const defaultHome = basedRouteHref(base, "home");
  const homeHref = allowedRouteHref(
    base,
    navigation,
    view.homeHref ?? (defaultHome && `${defaultHome}#live-now`),
    "home",
    { selectNamespace: true },
  );
  const myAgentsHref =
    allowedRouteHref(
      base,
      navigation,
      basedRouteHref(base, "my_agents"),
      "my_agents",
      { selectNamespace: true },
    ) ?? homeHref;
  const liveWork = myAgentsHref && !view.firstRun && (
    <Button
      variant="secondary"
      render={<a href={myAgentsHref} />}
      onClick={(event) => {
        followRouteLink(event, myAgentsHref, navigation.onNavigate);
      }}
    >
      {t("web.catchUp.inbox.myAgents")}
    </Button>
  );
  const paging = view.older && pagingStates[view.older];
  const { onLoadOlder } = view;
  const older = paging &&
    !(tab === "waiting" && rows.length === 0 && !view.count) &&
    !(tab === "all" && allRows.length === 0 && paging === "more") &&
    (paging === "end"
      ? tab === "all" && allRows.length > 0
      : Boolean(onLoadOlder)) && (
      <div data-older>
        <LoadMore
          key={tab}
          state={paging}
          label={
            tab === "all"
              ? t("web.catchUp.inbox.older")
              : t("web.catchUp.inbox.loadMoreRequests")
          }
          loadingLabel={
            tab === "all"
              ? t("web.catchUp.inbox.loadingOlderUpdates")
              : t("web.catchUp.inbox.loadingMoreRequests")
          }
          failedLabel={
            tab === "all"
              ? t("web.catchUp.inbox.olderUpdatesFailed")
              : t("web.catchUp.inbox.moreRequestsFailed")
          }
          onLoad={() => {
            if (tab === "waiting")
              pagedRows.current = new Set(rows.map(({ id }) => id));
            onLoadOlder?.();
          }}
        />
      </div>
    );
  const nestedDialog =
    phonePane &&
    !centeredEnd &&
    currentId &&
    view.recordDialog?.id === currentId
      ? view.recordDialog.content
      : undefined;
  const closedPane =
    view.closed && view.closed.id === currentId ? view.closed : undefined;
  // A card that left the list stays beside it; a phone's may sit behind a shut sheet.
  const keptBeside =
    !phone &&
    view.selected?.section === "queue" &&
    !selectedRow &&
    currentId !== undefined;
  const pane = currentId && (
    <InboxPane
      phone={phone}
      open={phonePane}
      detail={detail}
      positionLabel={
        closedPane?.reason === "no-access"
          ? undefined
          : (positionLabel ??
            (phonePosition?.id === currentId
              ? phonePosition.label
              : undefined) ??
            (phone &&
            selectedOutcome &&
            !heldPicks[currentId] &&
            (current?.kind === "Question" ||
              (current?.kind === "Approval" && !current.review))
              ? t("web.catchUp.inbox.title")
              : undefined))
      }
      moreActions={phone ? <span ref={setPhoneMoreEl} /> : undefined}
      status={closedPane ? undefined : view.destinationStatus}
      initialFocus={closedPane ? undefined : paneFocus}
      title={
        closedPane?.reason === "no-access" || tab === "all" || !queueRecord
          ? t("web.catchUp.inbox.activityDetails")
          : picked
            ? t("web.catchUp.inbox.resolvedKind", {
                kind: kindSelectKey(queueRecord.kind),
              })
            : t("web.catchUp.inbox.kindFromAsker", {
                kind: kindLabel(t, queueRecord.kind),
                asker: `\u2068${queueRecord.askerLabel ?? queueRecord.asker}\u2069`,
              })
      }
      onClose={() => {
        closePane(currentId);
      }}
    >
      {content}
      {nestedDialog}
    </InboxPane>
  );
  function recordName(id: string) {
    if (id === "mark-all") return undefined;
    const request = inboxRequests(view).find((item) => item.id === id);
    if (request) return requestWords(t, request) || id;
    const item = inboxActivities(view).find((item) => item.id === id);
    return item?.title || item?.text || item?.object || id;
  }
  const markAllError = tab === "all" ? view.errors?.["mark-all"] : undefined;
  const { receipt } = view;
  const refusedRow = receipt?.refused ? receipt.row : undefined;
  const collectOpen = (list: readonly Request[]): string[] =>
    list.flatMap((r) => [
      ...(isPending(r) ? [r.id] : []),
      ...(r.fold ? collectOpen(r.fold) : []),
    ]);
  const openIds = new Set([
    ...collectOpen(rows),
    ...collectOpen(also),
    ...collectOpen(
      allRows.flatMap(({ request }) => (request ? [request] : [])),
    ),
  ]);
  // An activity's record shows no words, so only the request's own record takes them off this list.
  const paneRequestId = paneRecordId && paneRequest?.id;
  const leftList = Object.entries(written).flatMap(
    ([key, { requestId, proposalId, spaceId, sent, text }]) =>
      text.trim() &&
      !openIds.has(requestId) &&
      paneRequestId !== requestId &&
      !view.lostReplies?.has(requestId) &&
      !(proposalId
        ? sent && sendOpen(requestId, proposalId)
        : busy.has(`decision:${requestId}`))
        ? [
            {
              id: key,
              text,
              title:
                loading ||
                listError ||
                (view.closed?.id === requestId &&
                  view.closed.reason === "no-access") ||
                (spaceId && view.canReadSpace?.({ id: spaceId }) === false)
                  ? undefined
                  : writtenTitles[key],
            },
          ]
        : [],
  );
  const receiptShown =
    refusedRow !== undefined &&
    projection.errors?.[refusedRow] !== undefined &&
    (refusedRow === view.recordDialog?.id ||
      refusedRow === paneRecordId ||
      (recordVisible &&
        paneRequest?.fold?.some((child) => child.id === refusedRow)) ||
      (refusedRow === "mark-all" && markAllError) ||
      (listVisible &&
        rowNavigation.some(
          (row) => row.id === refusedRow && row.section !== "resolved",
        )));
  const listView = paneRecordId
    ? { ...view, errors: { ...view.errors, [paneRecordId]: undefined } }
    : view;
  const newForYou =
    view.newWork?.some(({ id }) => view.unread.has(id)) ||
    (view.newWorkOlder !== undefined && view.newWorkOlder !== "done");
  const hasOpenRecord = Boolean(currentId && (!phone || open));
  const showingEmptyCard = Boolean(
    view.emptyCard &&
    !(view.emptyCardIsOffer && also.length) &&
    !((pickedAlso || hasOpenRecord) && view.emptyCardSaysNothingWaiting),
  );
  const hasBanner =
    view.hasBanner ?? Boolean(view.inboxBanner || view.linkedClosed);
  const hasResolvedBand =
    resolvedToday.length > 0 || Boolean(view.onResolvedFilterChange);
  const isRelayed = view.resolvedFilter === "relayed";
  const showEmptyState =
    tab === "waiting" &&
    !loading &&
    !listError &&
    !isRelayed &&
    !rows.length &&
    !hasFilters &&
    !view.count &&
    !hasOpenRecord &&
    !newForYou &&
    !showingEmptyCard &&
    !pickedAlso &&
    !hasBanner;
  const onlyResolved = showEmptyState && !also.length && hasResolvedBand;
  // Only a message about the whole tab centers the page; anything else keeps its layout.
  const emptyPage =
    !loading &&
    !listError &&
    !hasFilters &&
    !view.count &&
    !hasOpenRecord &&
    !isRelayed &&
    (tab === "all"
      ? !allRows.length
      : !rows.length &&
        !also.length &&
        !hasResolvedBand &&
        !newForYou &&
        (view.emptyCard ? view.emptyCardSaysNothingWaiting : !hasBanner));
  const onlyResolvedPage = onlyResolved;
  const title = (
    <div className={css.titleWrap}>
      <div className={css.titleLine} data-empty={emptyPage || undefined}>
        <h1 ref={heading} tabIndex={-1}>
          {t("web.catchUp.inbox.title")}
        </h1>
      </div>
    </div>
  );

  if (
    !isReleased("inbox", navigation.released) ||
    !routeIsVisible(navigation, "inbox")
  )
    return null;

  if (view.status === "no-access" || offlineUnloaded)
    return (
      <InboxFrame
        view={view}
        breadcrumb={undefined}
        title={undefined}
        phoneWorkspaceFooter={undefined}
        counts={{ waiting: 0, unread: 0, spaces: {} }}
      >
        {view.status === "no-access" ? (
          <AddressStateView
            state="no-access"
            backLabel={t("web.catchUp.inbox.goToMyInbox")}
            phone={phone}
            backHref={backHref}
            onNavigate={navigation.onNavigate}
          />
        ) : (
          <AddressStateView
            state="offline"
            phone={phone}
            detail={t("web.catchUp.inbox.offlineDetail")}
            onRetry={() => {
              view.onRetry("connection");
            }}
          />
        )}
      </InboxFrame>
    );

  const showControls =
    !problem &&
    (tab === "all"
      ? activities.length > 0 || hasFilters || loading
      : rows.length > 0 ||
        view.count > 0 ||
        hasFilters ||
        (view.resolvedFilter === "relayed" &&
          ((view.relayedTotal ?? 0) > onePage ||
            Boolean(view.relayedOlder && view.relayedOlder !== "done"))));
  function advanceLinkedEnd() {
    if (linkedNext) pick(linkedNext.id, "queue", true);
    else view.onLeaveLinkedClosed?.();
  }

  const linkedEnd = view.linkedClosed && (
    <LinkedRequestEnd
      id={view.linkedClosedId ?? ""}
      phone={phone}
      title={t(
        view.linkedClosed === "stale"
          ? "web.catchUp.inbox.linkedRequestStale"
          : "web.catchUp.inbox.linkedRequestWithdrawn",
      )}
      action={
        <Button variant="primary" size="touch" onClick={advanceLinkedEnd}>
          {t(
            linkedNext
              ? "web.catchUp.inbox.nextRequest"
              : "web.catchUp.inbox.backToInbox",
          )}
        </Button>
      }
    />
  );
  return (
    <InboxFrame
      view={view}
      title={undefined}
      onInboxKey={onInboxKey}
      onInboxNavigate={() => {
        setOpen(false);
        if (tab !== "waiting") view.onTabChange("waiting");
      }}
    >
      <div
        className={css.page}
        onKeyDown={(event) => {
          if (
            view.frame ||
            registerInboxKey ||
            phone ||
            !view.shortcutsEnabled ||
            event.defaultPrevented ||
            event.altKey ||
            event.ctrlKey ||
            event.metaKey ||
            event.shiftKey ||
            event.nativeEvent.isComposing
          )
            return;
          const element = event.target;
          if (
            !(element instanceof HTMLElement) ||
            element.closest(
              "input, textarea, select, [contenteditable], [role=combobox], [role=dialog], [role=menu]",
            )
          )
            return;
          if (
            event.key === "Enter" &&
            element.closest("button, a, summary, [role=button], [role=tab]")
          )
            return;
          if (onInboxKey(event.key)) event.preventDefault();
        }}
        data-phone={phone || undefined}
        data-framed={Boolean(view.frame) || undefined}
        data-page-column="record"
        data-empty={emptyPage || undefined}
        data-only-resolved={onlyResolvedPage || undefined}
        data-centered-end={
          centeredEnd || (phone && Boolean(linkedEnd)) || undefined
        }
      >
        {phone && showControls && !centeredEnd && !linkedEnd && (
          <PhoneHeaderEnd>{controls}</PhoneHeaderEnd>
        )}
        {phone && <VisuallyHidden>{title}</VisuallyHidden>}
        {view.offline ? (
          <OfflineNotice
            onRetry={() => {
              view.onRetry("connection");
            }}
          >
            {t("web.catchUp.inbox.offlineBanner")}
          </OfflineNotice>
        ) : view.readError && listVisible ? (
          <OfflineNotice
            onRetry={() => {
              heading.current?.focus();
              view.onRetry("list");
            }}
          >
            {t("web.catchUp.inbox.staleBanner", { detail: view.readError })}
          </OfflineNotice>
        ) : (
          <FrameOfflineNotice />
        )}
        <FailedWrites
          retries={view.writeRetries?.filter(({ id }) => id !== paneRecordId)}
          nameOf={recordName}
          returnFocus={() => {
            heading.current?.focus();
          }}
        />
        {!phonePane && receipt?.message && !receiptShown && (
          <Notice
            tone={receipt.refused ? "danger" : "info"}
            role={receipt.refused ? "alert" : "status"}
          >
            {receipt.message}
          </Notice>
        )}
        {view.inboxBanner}
        {linkedEnd &&
          (phone ? (
            <div className={css.centeredEnd}>
              <InboxEndBar phone back={() => view.onLeaveLinkedClosed?.()}>
                {linkedNext && (
                  <RequestEndMenu>
                    <MenuItem value="next" onSelect={advanceLinkedEnd}>
                      {t("web.catchUp.inbox.nextRequest")}
                    </MenuItem>
                  </RequestEndMenu>
                )}
              </InboxEndBar>
              <div className={css.endRecord}>
                <div className={css.closedAddress}>{linkedEnd}</div>
              </div>
            </div>
          ) : (
            <div className={css.closedAddress}>{linkedEnd}</div>
          ))}
        {leftList.length > 0 && (
          <div className={css.unsentBlock}>
            {leftList.map(({ id, text, title }) => (
              <UnsentWords
                key={id}
                title={title}
                words={text}
                phone={phone}
                onDismiss={() => {
                  // One Knowledge change's words leave the others under its request.
                  if (!written[id]?.proposalId)
                    forgetDraft(written[id]?.requestId ?? id);
                  dropWritten(id);
                }}
              />
            ))}
          </div>
        )}
        {centeredEnd && (
          <div className={css.centeredEnd}>
            <InboxEndBar
              phone={phone}
              back={() => {
                if (currentId) {
                  setDismissedPane(currentId);
                  closePane(currentId);
                }
              }}
            >
              {phone && <span ref={setPhoneMoreEl} />}
            </InboxEndBar>
            <div ref={phone ? detail : undefined} className={css.endRecord}>
              {content}
            </div>
          </div>
        )}
        <InboxTabs
          hidden={Boolean(view.linkedClosed || centeredEnd)}
          allTab={allTab}
          tab={tab}
          title={phone ? undefined : title}
          controls={!phone && showControls ? controls : undefined}
          count={
            !loading && !problem && view.count > 0 ? view.count : undefined
          }
          onChange={(value) => {
            if (value !== "waiting" && value !== "all") return;
            endClosed();
            setOpen(false);
            view.onTabChange(value);
          }}
        >
          {tab === "waiting" && (
            <WaitingPanel allTab={allTab}>
              {problem ??
                (loading
                  ? skeleton
                  : (() => {
                      const newForYouNode = (
                        <NewForYou
                          view={view}
                          display={displayChoice}
                          readPending={busy}
                          mark={readChange}
                          all={allNew}
                          onShowAll={() => {
                            setAllNew(true);
                          }}
                        />
                      );
                      const emptyBlock = (
                        <PageListState
                          pose="approved"
                          title={
                            projection.joinWaitsOn
                              ? emptyTitle
                              : t(
                                  "web.catchUp.inbox.nothingWaitingWithoutNamespace",
                                )
                          }
                          line={t("web.catchUp.inbox.nothingWaitingDrawnLine")}
                          actionContent={liveWork}
                        />
                      );
                      const waitingSplit = (
                        <div
                          ref={answerScope}
                          className={css.split}
                          data-only-resolved={onlyResolved || undefined}
                          data-no-pane={
                            !phone && !pane && !onlyResolved && !emptyPage
                              ? ""
                              : undefined
                          }
                        >
                          <WaitingList
                            top={
                              (newForYou ||
                                (hasOpenRecord && !showingEmptyCard)) &&
                              !rows.length &&
                              !view.count &&
                              !hasFilters &&
                              !isRelayed ? (
                                <>
                                  {newForYouNode}
                                  <p className={css.quietEmpty}>
                                    {t("web.catchUp.inbox.nothingWaitsQuiet")}
                                  </p>
                                </>
                              ) : (
                                newForYouNode
                              )
                            }
                            rows={rows}
                            resolved={resolvedRows}
                            view={listView}
                            display={displayChoice}
                            list={queueList}
                            viewed={viewed}
                            cues={cues}
                            selected={currentId}
                            also={also}
                            orgName={orgActor?.name}
                            hasFilters={hasFilters}
                            relayedEnd={
                              view.relayedOlder && (
                                <LoadMore
                                  state={pagingStates[view.relayedOlder]}
                                  label={t("web.catchUp.inbox.loadMoreRelayed")}
                                  loadingLabel={t(
                                    "web.catchUp.inbox.loadingMoreRelayed",
                                  )}
                                  failedLabel={t(
                                    "web.catchUp.inbox.moreRelayedFailed",
                                  )}
                                  onLoad={() => {
                                    view.onLoadRelayed?.();
                                  }}
                                />
                              )
                            }
                            alsoEnd={
                              view.alsoDecideOlder && (
                                <LoadMore
                                  state={pagingStates[view.alsoDecideOlder]}
                                  label={t(
                                    "web.catchUp.inbox.loadMoreRequests",
                                  )}
                                  loadingLabel={t(
                                    "web.catchUp.inbox.loadingMoreRequests",
                                  )}
                                  failedLabel={t(
                                    "web.catchUp.inbox.moreRequestsFailed",
                                  )}
                                  onLoad={() => {
                                    view.onLoadAlsoDecide?.();
                                  }}
                                />
                              )
                            }
                            end={older}
                            undo={undo}
                            undoTakeBack={(item) => takeBack(item, true)}
                            zones={zones}
                            toggle={(next) => {
                              const openedRelayed =
                                next.includes("relayed") &&
                                !zones.includes("relayed");
                              const closedRelayed =
                                !next.includes("relayed") &&
                                zones.includes("relayed");
                              const openedResolved =
                                next.includes("resolved") &&
                                !zones.includes("resolved");
                              if (openedRelayed) {
                                setZones(
                                  next.filter((zone) => zone !== "resolved"),
                                );
                                view.onResolvedFilterChange?.("relayed");
                                return;
                              }
                              if (closedRelayed) {
                                setZones(next);
                                if (view.resolvedFilter === "relayed")
                                  view.onResolvedFilterChange?.("recent");
                                return;
                              }
                              if (
                                openedResolved &&
                                view.resolvedFilter === "relayed"
                              ) {
                                setZones(
                                  next.filter((zone) => zone !== "relayed"),
                                );
                                view.onResolvedFilterChange?.("recent");
                                return;
                              }
                              setZones(next);
                            }}
                            pick={pick}
                            receipt={(item) =>
                              receiptOf(
                                t,
                                item,
                                view,
                                takeBack(item),
                                takeBack(item, true),
                              ) ?? {
                                words: item.state ?? item.note,
                                when: readTime(item.minutes).label,
                              }
                            }
                          />
                          {!phone && pane}
                        </div>
                      );
                      if (onlyResolved) {
                        return (
                          <div
                            className={css.emptyCenter}
                            data-only-resolved=""
                          >
                            {emptyBlock}
                            {waitingSplit}
                          </div>
                        );
                      }
                      return (
                        <>
                          {!rows.length &&
                            !isRelayed &&
                            (hasFilters ? (
                              <NoListMatches
                                message={t("web.catchUp.inbox.noRequestsMatch")}
                                onClear={() => {
                                  view.onFiltersChange({});
                                }}
                              />
                            ) : view.count ? null : showingEmptyCard ? (
                              view.emptyCard
                            ) : showEmptyState && !keptBeside ? (
                              <div className={css.emptyCenter}>
                                {emptyBlock}
                              </div>
                            ) : null)}
                          {waitingSplit}
                        </>
                      );
                    })())}
            </WaitingPanel>
          )}
          {tab === "all" && (
            <TabsPanel value="all" className={css.tabPanel}>
              {markAllError && (
                <Notice tone="danger" role="alert">
                  {markAllError}
                </Notice>
              )}
              {problem ??
                (loading ? (
                  skeleton
                ) : (
                  <>
                    {!allRows.length &&
                      (hasFilters ? (
                        <NoListMatches
                          onClear={() => {
                            view.onFiltersChange({});
                          }}
                        />
                      ) : (
                        <PageListState
                          title={t("web.catchUp.inbox.nothingHereYet")}
                          line={t("web.catchUp.inbox.nothingHereLine")}
                        />
                      ))}
                    {(allRows.length > 0 || activeAll || older) && (
                      <div
                        ref={answerScope}
                        className={css.split}
                        data-no-pane={
                          !phone && !pane && !emptyPage ? "" : undefined
                        }
                        data-layout-columns
                      >
                        <AllList
                          rows={allRows}
                          phone={phone}
                          display={displayChoice}
                          actors={view.actors}
                          org={orgActor}
                          spaces={view.spaces}
                          readTime={readTime}
                          selected={phone ? undefined : activeAll?.id}
                          unread={unread}
                          listRef={allList}
                          mark={readChange}
                          readPending={busy}
                          errors={listView.errors}
                          choose={(item, keyboard) => {
                            if (!isOpenRequest(item) && unread.has(item.id))
                              readChange(item, true);
                            pick(item.id, "all", keyboard);
                          }}
                          takenBack={view.takenBack}
                          undos={Object.fromEntries(
                            allRows.map((item) => [
                              item.id,
                              isTakenBack(view.takenBack, item.id)
                                ? takeBack(item, true)
                                : item.request && undo(item.request),
                            ]),
                          )}
                          end={older}
                        />
                        {!phone && pane}
                      </div>
                    )}
                  </>
                ))}
            </TabsPanel>
          )}
        </InboxTabs>
      </div>
      {/* Keep the record’s modal mounted while the list refreshes. */}
      {phone && !centeredEnd && pane}
      {!nestedDialog && view.recordDialog?.content}
      <ConfirmDialogPresence
        presentation={effectsPresentation}
        selection={showEffects ? effects : undefined}
      >
        {(source, presence) => (
          <TakeBackDialog
            {...presence}
            phone={phone}
            effects={source.receipt?.effect ? [source.receipt.effect] : []}
            onConfirm={() => {
              if (effectsTarget?.activity === source) effectsTarget.confirm();
              else takeBack(source)?.();
              closeEffects();
            }}
            onClose={closeEffects}
            onOpenChangeComplete={(open) => {
              presence.onOpenChangeComplete(open);
              if (!open) setClosingEffects(false);
            }}
          />
        )}
      </ConfirmDialogPresence>
      <ConfirmDialog
        open={discardOpen && holdDraft}
        presentation={effectsPresentation}
        onOpenChange={(next, details) => {
          if (!next) {
            if (details.reason !== "action") clearBackTarget();
            setDiscardOpen(false);
          }
        }}
        title={t("web.catchUp.inbox.discardTitle")}
        description={t("web.catchUp.inbox.discardDescription")}
        confirmLabel={t("web.catchUp.inbox.discardVerb")}
        cancelLabel={t("web.catchUp.inbox.keepWriting")}
        tone="danger"
        onConfirm={async () => {
          setDiscardOpen(false);
          setWritten({});
          setWrittenTitles({});
          if (!(await leaveBackStep(true))) window.history.back();
        }}
      />
    </InboxFrame>
  );
}
