"use client";

import { agentName } from "../../agent-name";
import { useLocale, useTranslations } from "#translator";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import type { KindActor } from "@lorebay/ui/kind-mark";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import type { Translate } from "@lorebay/ui/messages";
import { endOfDay, formats } from "@lorebay/ui/format";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";

import type { GoalConfirmation } from "../../api/goal-confirmation";
import type { InboxAgent } from "../../api/notifications";
import { LostAccessBanner } from "../../shell/lost-access-banner";
import { leaveBackStep } from "../../shell/back-step";
import {
  requiresInboxHandoff,
  type InboxFocusRequestDetail,
  type InboxOperation,
  type InboxRequest,
  type NotMe,
} from "../../api/requests";
import { routePath } from "../../routes";
import type { FrameData } from "../../server/frame";
import {
  connectionMissingKey,
  newIdempotencyKey,
  refusalText,
  signInUnreachableKey,
} from "../../shell/action-result";
import type { WebMessageKey } from "../../../messages";
import type { NotificationGroup } from "../../slots";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import { usePageRoutes } from "../../shell/page-routes";
import {
  routeIsVisible,
  type RouteNavigation,
} from "../../shell/route-navigation";
import type {
  InboxDecisionBinding,
  InboxDecisionResult,
  InboxSelection,
  InboxSubject,
  InboxWriteReceipt,
} from "../../views/catch-up/notifications/inbox/inbox-model";
import {
  InboxView,
  inboxEmptyTitle,
} from "../../views/catch-up/notifications/inbox/inbox-view";
import { TakeBackDialog } from "../../views/spaces/requests/take-back-dialog";
import { goalOutcome } from "../../views/spaces/requests/goal-outcome";
import {
  type DecisionDetails,
  type HeldPick,
  type Outcome,
} from "../../views/spaces/requests/request";
import type {
  focusInbox,
  olderInbox,
  refreshInbox,
  takeBackKnowledge,
  InboxDetail,
  InboxFocus,
  InboxIntent,
  InboxReceipt,
  InboxScope,
  InboxSubmission,
  PrepareInboxSubmission,
} from "../actions/inbox";
import type { KnowledgeReview } from "../../api/decision-review";
import type { GoalDecisionResult } from "../../views/spaces/goals/confirm-achieved/confirm-achieved-view";
import type {
  InboxCursor,
  InboxData,
  InboxFilters,
  InboxItem,
  InboxPageData,
} from "./inbox-data";
import { ConnectAi } from "./connect-ai-client";
import { HoldMove } from "../layouts/moved-address";
import type { Connect } from "./connect-ai-data";
import { GoalConfirmationView } from "../../views/spaces/requests/waiting-on-you/goal-confirmation-view";
import {
  activityTime,
  asRequestAddress,
  canReverseUpdate,
  decisionActions,
  exactDecision,
  inboxFilterChoices,
  filterSelections,
  operationVerb,
  questionReceiptTrail,
  readFocus,
  requestRowActivity,
  requestView,
  resolutionOutcome,
  reversalBinding,
  updateActivity,
  verbForRequest,
  withSettledProposals,
  type SettledProposals,
} from "./inbox-projection";
import { networkResult } from "./network-result";
import { refreshErrorCodes } from "./request-decision";
import { closedRequestNotice } from "./request-projection";
import {
  clearMemoryDraft,
  clearMemoryDraftIfMatches,
  clearMemoryInboxSelectionIfMatches,
  hasMemoryDraft,
  readMemoryDrafts,
  readMemoryInboxSelection,
  writeMemoryDraft,
  writeMemoryInboxSelection,
  type MemoryDraftOwner,
  type SavedInboxSelection,
} from "./unsent-draft-memory";
import { watchReadReturn } from "./use-fresh-read";

const phoneMedia = "(width <= 760px)";
const noHold = new Set<string>();
const empty = {};
const handOffReasonKeys = {
  role_changed: "web.catchUp.inbox.reasonRoleChanged",
  member_removed: "web.catchUp.inbox.reasonMemberRemoved",
  member_left: "web.catchUp.inbox.reasonMemberLeft",
  person_removed: "web.catchUp.inbox.reasonPersonRemoved",
  person_left: "web.catchUp.inbox.reasonPersonLeft",
} as const;
type Older = "idle" | "loading" | "error" | "done";
type ClientText =
  | {
      kind: "refusal";
      messageKey?: Parameters<Translate>[0];
      detail?: string;
      fieldErrors?: readonly { field: string; detail: string }[];
      fallback: WebMessageKey;
      brand?: boolean;
    }
  | {
      kind: "unavailable";
      messageKey?: Parameters<Translate>[0];
      detail?: string;
    }
  | { kind: "key"; key: WebMessageKey; brand?: boolean }
  | { kind: "raw"; text: string };

function showText(t: Translate, text: ClientText): string {
  if (text.kind === "raw") return text.text;
  if (text.kind === "key")
    return text.brand ? t(text.key, { brand: t("brand") }) : t(text.key);
  if (text.kind === "unavailable") {
    const known =
      text.messageKey === signInUnreachableKey ||
      text.messageKey === connectionMissingKey;
    return (
      (known && refusalText(t, text)) ||
      t("web.catchUp.inbox.writeUnavailable", { brand: t("brand") })
    );
  }
  const primary =
    refusalText(t, text) ??
    (text.brand ? t(text.fallback, { brand: t("brand") }) : t(text.fallback));
  const fields = (text.fieldErrors ?? [])
    .filter(({ detail }) => detail !== text.detail)
    .map(({ field, detail }) =>
      t("web.catchUp.inbox.fieldError", { field, detail }),
    );
  return [primary, ...fields].join(" ");
}

type ClientReceipt = Omit<InboxWriteReceipt, "message"> & {
  message: ClientText;
};

type ClosedInboxRequest = Extract<
  InboxFocusRequestDetail,
  { state: "withdrawn" | "stale" }
>;

function closedAsInboxRequest(row: ClosedInboxRequest): InboxRequest {
  return { ...row, state: "resolved", resolution: null, decisions: [] };
}

type SelectedRecord = { position: InboxSelection; source: InboxItem };
type FocusState = {
  source: InboxItem;
  detail: InboxDetail;
  receivedAt: number;
  verifiedMissing?: boolean;
};

function subscribePhone(notify: () => void) {
  const media = matchMedia(phoneMedia);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

function itemId(item: InboxItem) {
  return "row" in item ? item.row.id : item.update.id;
}

function windowItems(data: InboxData, tab: InboxFilters["tab"]): InboxItem[] {
  return tab === "all"
    ? data.items
    : [
        ...(data.waiting?.items ?? []),
        ...(data.waiting?.also_decide ?? []),
        ...(data.waiting?.resolved ?? []),
      ].map((row) => ({ row }));
}

function addressedRecord(
  data: InboxData,
  tab: InboxFilters["tab"],
  address?: string,
  linked?: InboxRequest,
): SelectedRecord | undefined {
  if (!address) return;
  const source =
    windowItems(data, tab).find(
      (item) =>
        "row" in item && (item.row.id === address || item.row.key === address),
    ) ?? (linked?.id === address ? { row: linked } : undefined);
  if (source)
    return {
      source,
      position: {
        id: itemId(source),
        section:
          tab === "all"
            ? "all"
            : "row" in source && source.row.state === "resolved"
              ? "resolved"
              : "queue",
      },
    };
}

function appendPage(base: InboxData, page: InboxPageData): InboxData {
  const ids = new Set(base.items.map(itemId));
  const previous = new Set(base.waiting?.items.map(({ id }) => id));
  const waiting =
    base.waiting && page.waiting
      ? {
          ...base.waiting,
          ...page.waiting,
          items: [
            ...base.waiting.items,
            ...page.waiting.items.filter(({ id }) => !previous.has(id)),
          ],
          also_decide: base.waiting.also_decide,
          resolved: base.waiting.resolved,
        }
      : base.waiting;
  return {
    ...base,
    waiting,
    readAt: page.readAt,
    cursor: page.cursor,
    items: [
      ...base.items,
      ...page.items.filter((item) => !ids.has(itemId(item))),
    ],
  };
}

function appendNewWork(base: InboxData, page: InboxPageData): InboxData {
  const ids = new Set(base.newWork?.map(({ id }) => id));
  return {
    ...base,
    newWorkCursor: page.newWorkCursor,
    newWork: [
      ...(base.newWork ?? []),
      ...(page.newWork ?? []).filter(({ id }) => !ids.has(id)),
    ],
  };
}

function appendAlsoDecide(base: InboxData, page: InboxPageData): InboxData {
  if (!base.waiting) return base;
  const ids = new Set(base.waiting.also_decide.map(({ id }) => id));
  return {
    ...base,
    readAt: page.readAt,
    alsoDecideCursor: page.alsoDecideCursor,
    alsoDecideHasMore: page.alsoDecideHasMore,
    waiting: {
      ...base.waiting,
      also_decide: [
        ...base.waiting.also_decide,
        ...(page.alsoDecide ?? []).filter(({ id }) => !ids.has(id)),
      ],
    },
  };
}

function deadlineOf(
  hold: { deadline: string; server_time: string },
  receivedAt = Date.now(),
) {
  return (
    receivedAt +
    Math.max(0, Date.parse(hold.deadline) - Date.parse(hold.server_time))
  );
}

type Accepted = {
  intent: InboxIntent;
  key: string;
  row: string;
  respond: (receipt: InboxReceipt) => void;
  execute?: () => Promise<InboxSubmission>;
  pending: boolean;
};

function sameReversal(left: NotMe, right: NotMe) {
  const a = reversalBinding(left);
  const b = reversalBinding(right);
  return (
    a.operation === b.operation &&
    a.targetId === b.targetId &&
    a.version === b.version
  );
}

function decidedOn(item: InboxItem) {
  if (!("row" in item)) return [item.update.id];
  const { id, state, space, target, hold, decisions, resolution } = item.row;
  return [
    id,
    state,
    space?.id,
    target?.version,
    hold?.state,
    hold?.deadline,
    decisions.map((decision) => [
      decision.operation,
      decision.bound,
      decision.requires_step_up,
      decision.channel_limit,
      decision.required_parts,
    ]),
    resolution?.version,
    resolution?.not_me?.state,
  ];
}

function samePayload(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true;
  if (Array.isArray(left) || Array.isArray(right))
    return (
      Array.isArray(left) &&
      Array.isArray(right) &&
      left.length === right.length &&
      left.every((item, index) => samePayload(item, right[index]))
    );
  if (!left || !right || typeof left !== "object" || typeof right !== "object")
    return false;
  const a = Object.entries(left).filter(([, value]) => value !== undefined);
  const b = Object.entries(right).filter(([, value]) => value !== undefined);
  return (
    a.length === b.length &&
    a.every(
      ([key, value]) =>
        Object.hasOwn(right, key) &&
        samePayload(value, right[key as keyof typeof right]),
    )
  );
}

function sameSubmission(left: InboxIntent, right: InboxIntent) {
  switch (left.kind) {
    case "mark":
      return (
        right.kind === left.kind &&
        ("through" in left.body
          ? "through" in right.body && left.body.through === right.body.through
          : "task" in left.body
            ? "task" in right.body && left.body.task === right.body.task
            : "update" in right.body &&
              left.body.update === right.body.update &&
              left.body.read === right.body.read)
      );
    case "not-me":
      return (
        right.kind === left.kind &&
        left.phase === right.phase &&
        sameReversal(left.target, right.target) &&
        samePayload(left.preview, right.preview)
      );
    case "decision":
      return (
        right.kind === left.kind &&
        left.operation === right.operation &&
        left.targetId === right.targetId &&
        Boolean(left.undo) === Boolean(right.undo) &&
        samePayload(left.bound, right.bound) &&
        samePayload(left.fields, right.fields)
      );
    default:
      return (
        right.kind === left.kind &&
        left.goal === right.goal &&
        left.revision === right.revision
      );
  }
}

function writeWords(t: Translate, intent: InboxIntent) {
  if (intent.kind === "mark") {
    if ("through" in intent.body) return t("web.catchUp.inbox.markAllRead");
    if ("task" in intent.body) return t("web.catchUp.inbox.markAsRead");
    return intent.body.read
      ? t("web.catchUp.inbox.markAsRead")
      : t("web.catchUp.inbox.markAsUnread");
  }
  if (
    (intent.kind === "decision" && intent.undo) ||
    (intent.kind === "not-me" && intent.phase === "undo")
  )
    return t("web.catchUp.inbox.undo");
  return intent.kind === "not-me"
    ? t("web.catchUp.inbox.takeBackAction")
    : t("web.catchUp.inbox.yourDecision");
}

type GoalIntent = Extract<InboxIntent, { kind: "goal-preview" }>;
type GoalConsent = { intent: GoalIntent; preview: GoalConfirmation };

// The same choice on the same record, worded or picked anew.
function replaces(next: InboxIntent, earlier: InboxIntent) {
  return (
    next.kind === "decision" &&
    earlier.kind === "decision" &&
    !next.undo &&
    !earlier.undo &&
    next.operation === earlier.operation &&
    next.targetId === earlier.targetId &&
    samePayload(next.bound, earlier.bound)
  );
}

type Preview = {
  source: InboxFocus;
  target: NotMe;
  space: Extract<InboxIntent, { kind: "not-me" }>["space"];
  row: string;
  items: unknown[];
  changed?: boolean;
};

export function InboxClient({
  scope,
  reader,
  data,
  frame,
  spacesComplete,
  displayTimeZone,
  filters,
  permissions,
  webBase,
  addressed,
  linked,
  actions,
  inboxBanner,
  lostAccess,
  inboxEmpty,
  connect,
  notificationGroups,
}: {
  scope: InboxScope;
  /** The reader's person ID in this namespace, which a resolution names. */
  reader?: string;
  data: InboxData;
  frame: FrameData;
  spacesComplete: boolean;
  displayTimeZone: string;
  filters: InboxFilters;
  permissions: ReadonlySet<string>;
  webBase: string;
  addressed?: string;
  linked?: InboxRequest;
  inboxBanner?: ReactNode;
  lostAccess?: { message?: string };
  /** The server's line under the Connect your AI card. */
  inboxEmpty?: ReactNode;
  connect?: Connect;
  notificationGroups: NotificationGroup | null;
  actions: {
    focusInbox: typeof focusInbox;
    olderInbox: typeof olderInbox;
    refreshInbox: typeof refreshInbox;
    takeBackKnowledge: typeof takeBackKnowledge;
    prepare: PrepareInboxSubmission;
  };
}) {
  const t = useTranslations();
  const locale = useLocale();
  const { focusInbox, olderInbox, refreshInbox, takeBackKnowledge, prepare } =
    actions;
  const refreshPage = useAppRefresh();
  const navigate = useAppNavigate();
  const pageRoutes = usePageRoutes();
  const withPages = (navigation: RouteNavigation) => ({
    ...navigation,
    pageRoutes,
  });
  const phone = useSyncExternalStore(
    subscribePhone,
    () => matchMedia(phoneMedia).matches,
    () => false,
  );
  const [windowState, setWindow] = useState({
    origin: data,
    data,
    filters,
    matches: true,
  });
  const inboxOwner = useMemo<MemoryDraftOwner>(
    () => ({
      viewer: scope.viewer,
      namespaceId: scope.namespaceId,
      slot: "inbox",
    }),
    [scope.viewer, scope.namespaceId],
  );
  const [initialWritten] = useState(() => readMemoryDrafts(inboxOwner));
  const clearedTokenRef = useRef(0);
  const [clearedDrafts, setClearedDrafts] = useState<
    Readonly<Record<string, number>>
  >({});
  const markDraftCleared = useEffectEvent((id: string) => {
    clearedTokenRef.current += 1;
    const token = clearedTokenRef.current;
    setClearedDrafts((prior) => ({ ...prior, [id]: token }));
  });
  const [initialSelection] = useState<{
    selection?: SelectedRecord;
    rechecking?: SavedInboxSelection;
  }>(() => {
    const saved = readMemoryInboxSelection(scope.viewer, scope.namespaceId);
    if (
      saved &&
      initialWritten[saved.id]?.trim() &&
      saved.addressed === addressed
    ) {
      const matchedSaved = windowItems(data, filters.tab).find(
        (item) => itemId(item) === saved.id,
      );
      if (matchedSaved) {
        return {
          selection: {
            position: { id: saved.id, section: saved.section },
            source: matchedSaved,
          },
        };
      }
      return { rechecking: saved };
    }
    return {
      selection: addressedRecord(data, filters.tab, addressed, linked),
    };
  });
  const [selection, select] = useState(initialSelection.selection);
  const [rechecking, setRechecking] = useState<SavedInboxSelection | undefined>(
    initialSelection.rechecking,
  );
  const [recheckError, setRecheckError] = useState<{
    id: string;
    detail: ClientText;
  }>();
  const [recheckAttempt, setRecheckAttempt] = useState(0);
  const [focus, setFocus] = useState<FocusState>();
  const [focusError, setFocusError] = useState<{
    source: InboxItem;
    detail: ClientText;
    missing?: boolean;
  }>();
  const [focusAttempt, setFocusAttempt] = useState(0);
  const [expiredPick, setExpiredPick] = useState<{
    row: string;
    deadline: string;
  }>();
  const [errorRows, setErrors] = useState<Readonly<Record<string, ClientText>>>(
    {},
  );
  const [readError, setReadError] = useState<ClientText>();
  const [loading, setLoading] = useState(false);
  const [older, setOlder] = useState<Older>(data.cursor ? "idle" : "done");
  const [newOlder, setNewOlder] = useState<Older>("idle");
  const [alsoOlder, setAlsoOlder] = useState<Older>("idle");
  const [failedWrites, setFailedWrites] = useState<
    { accepted: Accepted; detail: ClientText }[]
  >([]);
  const [answerSent, setAnswerSent] = useState<
    Readonly<Record<string, { text?: string }>>
  >({});
  const [heldOptionIds, setHeldOptionIds] = useState<
    Readonly<Record<string, { origin: InboxData }>>
  >({});
  const [finalizedOptionIds, setFinalizedOptionIds] = useState<
    ReadonlySet<string>
  >(() => new Set());
  const acceptedWrites = useRef(new Set<Accepted>());
  const [preview, setPreview] = useState<Preview>();
  const [goalConsent, setGoalConsent] = useState<GoalConsent>();
  const [sendingPreview, setSendingPreview] = useState(false);
  const [receipt, setReceipt] = useState<ClientReceipt>();
  const [localDecision, setLocalDecision] = useState<
    Record<string, InboxDecisionResult>
  >({});
  const [expiredReversal, setExpiredReversal] = useState<{
    row: string;
    target: NotMe;
    deadline: string;
  }>();
  const [reversalHold, setReversalHold] = useState<{
    row: string;
    target: Extract<NotMe, { state: "held" }>;
    until: number;
  }>();
  const [agentChoices, setAgentChoices] = useState(
    () => new Map<string, InboxAgent>(),
  );
  const [readOverrides, setReadOverrides] = useState<Record<string, boolean>>(
    {},
  );
  const [settledProposals, setSettledProposals] = useState<SettledProposals>(
    {},
  );
  const sequence = useRef(0);
  const windowRead = useRef<"refresh" | "older" | undefined>(undefined);
  const focusSequence = useRef(0);
  const latest = useRef(windowState);
  const lastAddress = useRef(addressed);
  const current = windowState.data;
  const query = windowState.filters;
  const waiting = current.waiting;
  const waitingRows = waiting?.items ?? [];
  const also = waiting?.also_decide ?? [];
  const resolved = waiting?.resolved ?? [];
  const allRows = current.items;
  const rows = useMemo(
    () => windowItems(current, query.tab),
    [current, query.tab],
  );
  const currentWindow = windowState.matches && windowState.origin === data;
  const matched = currentWindow
    ? rows.find((item) => itemId(item) === selection?.position.id)
    : undefined;
  const selected =
    matched ??
    selection?.source ??
    (rechecking
      ? undefined
      : windowState.matches
        ? query.tab === "waiting"
          ? rows.find((item) => "row" in item && item.row.state === "open")
          : rows[0]
        : undefined);
  const selectedId = selected ? itemId(selected) : undefined;
  const selectedSpace =
    selected && "row" in selected ? selected.row.space : null;
  const spaceMissingFromDirectory =
    selectedSpace !== null &&
    spacesComplete &&
    !frame.spaces.some(({ id }) => id === selectedSpace.id);
  const lostSelectedSpace =
    selectedSpace !== null && !permissions.has("read_content");
  if (
    lostSelectedSpace &&
    focus?.detail.kind === "request" &&
    focus.detail.row.id === selectedId
  )
    setFocus(undefined);
  // The loaded record stays through a reload, so a press isn't lost; the server refuses an old version.
  const detail =
    windowState.matches &&
    !lostSelectedSpace &&
    focus &&
    selected &&
    samePayload(decidedOn(focus.source), decidedOn(selected))
      ? focus.detail
      : undefined;
  const confirmedReadable =
    (!spaceMissingFromDirectory || Boolean(focus?.verifiedMissing)) &&
    (detail?.kind === "request" || detail?.kind === "closed_request");
  const hideUnverifiedSpace = spaceMissingFromDirectory && !confirmedReadable;

  function publishWindow(next: typeof windowState) {
    latest.current = next;
    setWindow(next);
  }

  const selectedRef = useRef(selected);
  useLayoutEffect(() => {
    selectedRef.current = selected;
  }, [selected]);

  const evictMention = useEffectEvent((id: string) => {
    const window = latest.current;
    publishWindow({
      ...window,
      data: {
        ...window.data,
        items: window.data.items.filter((item) => itemId(item) !== id),
      },
    });
    select((before) => (before?.position.id === id ? undefined : before));
    if (windowRead.current === "refresh") void refresh(window.filters);
  });

  useEffect(() => {
    if (!rechecking || !currentWindow) return;
    let active = true;
    void networkResult(() =>
      focusInbox(scope, {
        request: { id: rechecking.id, space: rechecking.space },
      }),
    ).then((result) => {
      if (!active) return;
      if (result.ok) {
        if (
          result.value.kind === "closed_request" ||
          result.value.kind === "request"
        ) {
          const row =
            result.value.kind === "closed_request"
              ? closedAsInboxRequest(result.value.row)
              : result.value.row;
          const source: InboxItem = { row };
          const rowSpace = row.space;
          const verifiedMissing = Boolean(
            rowSpace &&
            spacesComplete &&
            !frame.spaces.some(({ id }) => id === rowSpace.id),
          );
          select({
            position: { id: row.id, section: rechecking.section },
            source,
          });
          setFocus({
            source,
            detail: result.value,
            receivedAt: Date.now(),
            verifiedMissing,
          });
        }
        setRecheckError(undefined);
        setRechecking(undefined);
      } else {
        const missing =
          result.code.startsWith("not_found.") ||
          result.code === "access.denied";
        if (missing) {
          clearMemoryDraft(inboxOwner, rechecking.id);
          clearMemoryInboxSelectionIfMatches(
            scope.viewer,
            scope.namespaceId,
            rechecking.id,
          );
          markDraftCleared(rechecking.id);
          setRecheckError(undefined);
          setRechecking(undefined);
          return;
        }
        setRecheckError({
          id: rechecking.id,
          detail: {
            kind: "refusal",
            messageKey: result.messageKey,
            detail: result.detail,
            fallback: "web.catchUp.inbox.focusUnavailable",
          },
        });
      }
    });
    return () => {
      active = false;
    };
  }, [
    rechecking,
    recheckAttempt,
    currentWindow,
    focusInbox,
    scope,
    inboxOwner,
    spacesComplete,
    frame.spaces,
  ]);

  useEffect(() => {
    if (!currentWindow || !selected || lostSelectedSpace || rechecking) return;
    let active = true;
    const generation = focusSequence.current;
    const checkedMissing = spaceMissingFromDirectory;
    void networkResult(() => focusInbox(scope, readFocus(selected))).then(
      (result) => {
        if (!active || generation !== focusSequence.current) return;
        if (result.ok) {
          setFocusError(undefined);
          setFocus({
            source: selected,
            detail: result.value,
            receivedAt: Date.now(),
            verifiedMissing: checkedMissing,
          });
        } else {
          setFocus(undefined);
          const missing =
            result.code.startsWith("not_found.") ||
            result.code === "access.denied";
          if (missing && "row" in selected) {
            clearMemoryDraft(inboxOwner, selected.row.id);
            markDraftCleared(selected.row.id);
          }
          if (
            missing &&
            "update" in selected &&
            selected.update.kind === "comment"
          ) {
            evictMention(selected.update.id);
            return;
          }
          setFocusError({
            source: selected,
            detail: {
              kind: "refusal",
              messageKey: result.messageKey,
              detail: result.detail,
              fallback: "web.catchUp.inbox.focusUnavailable",
            },
            missing,
          });
        }
      },
    );
    return () => {
      active = false;
    };
  }, [
    focusInbox,
    scope,
    inboxOwner,
    selected,
    focusAttempt,
    currentWindow,
    current,
    lostSelectedSpace,
    spaceMissingFromDirectory,
    rechecking,
  ]);

  const [agentsFrom, setAgentsFrom] = useState<InboxData>();
  if (agentsFrom !== current) {
    setAgentsFrom(current);
    const next = new Map<string, InboxAgent>();
    function rememberAgent(agent: InboxAgent) {
      next.set(agent.id, agent);
    }
    for (const item of current.items) {
      if ("row" in item && item.row.asker.kind === "agent")
        rememberAgent(item.row.asker);
      if ("update" in item && item.update.agent)
        rememberAgent(item.update.agent);
    }
    for (const row of current.waiting?.items ?? [])
      if (row.asker.kind === "agent") rememberAgent(row.asker);
    if (next.size) setAgentChoices(new Map([...agentChoices, ...next]));
  }

  async function refresh(
    next: InboxFilters,
    changeSource = false,
    origin = latest.current.origin,
  ) {
    const generation = ++sequence.current;
    windowRead.current = "refresh";
    if (changeSource) {
      focusSequence.current++;
      setFocus(undefined);
      setFocusError(undefined);
      setLoading(true);
      setOlder("idle");
      setNewOlder("idle");
      setAlsoOlder("idle");
      publishWindow({
        ...latest.current,
        origin,
        filters: next,
        matches: false,
      });
    }
    setReadError(undefined);
    const result = await networkResult(() => refreshInbox(scope, next));
    if (generation !== sequence.current) return;
    windowRead.current = undefined;
    setLoading(false);
    if (!result.ok) {
      setReadError({
        kind: "refusal",
        messageKey: result.messageKey,
        detail: result.detail,
        fallback: "web.catchUp.inbox.loadFailed",
      });
      setOlder((before) => (before === "loading" ? "idle" : before));
      setNewOlder((before) => (before === "loading" ? "idle" : before));
      setAlsoOlder((before) => (before === "loading" ? "idle" : before));
      return;
    }
    setFocusError(undefined);
    publishWindow({ origin, data: result.value, filters: next, matches: true });
    setReadOverrides({});
    setOlder(result.value.cursor ? "idle" : "done");
    setNewOlder("idle");
    setAlsoOlder("idle");
  }

  const replaceOrigin = useEffectEvent(() => {
    if (latest.current.origin === data) return;
    sequence.current++;
    windowRead.current = undefined;
    const previous = latest.current.filters;
    const newAddress = addressed && lastAddress.current !== addressed;
    lastAddress.current = addressed;
    const wanted = {
      ...filters,
      agent: previous.agent,
      unread: previous.unread,
    };
    const changedSelection =
      newAddress ||
      previous.tab !== wanted.tab ||
      previous.space !== wanted.space ||
      previous.kind !== wanted.kind ||
      previous.order !== wanted.order;
    if (changedSelection) {
      setRechecking(undefined);
      setRecheckError(undefined);
      writeMemoryInboxSelection(scope.viewer, scope.namespaceId, undefined);
      select(addressedRecord(data, wanted.tab, addressed, linked));
    }
    if (wanted.agent || wanted.unread) {
      void refresh(wanted, changedSelection, data);
      return;
    }
    setFocusError(undefined);
    setReadOverrides({});
    setReadError(undefined);
    setLoading(false);
    setOlder(data.cursor ? "idle" : "done");
    setNewOlder("idle");
    setAlsoOlder("idle");
    publishWindow({ origin: data, data, filters: wanted, matches: true });
  });
  useLayoutEffect(() => {
    replaceOrigin();
  }, [data, scope]);

  const focusedRequest = useMemo(
    () =>
      detail?.kind === "request"
        ? withSettledProposals(detail, settledProposals)
        : undefined,
    [detail, settledProposals],
  );
  const currentHold = focusedRequest?.row.hold;
  const activeClock = currentHold?.state === "held" ? currentHold : undefined;
  const clockRow = focusedRequest?.row.id;
  const activeDeadline = activeClock?.deadline;
  const pickExpired =
    expiredPick?.row === clockRow && expiredPick?.deadline === activeDeadline;
  const localClock = focusedRequest
    ? localDecision[focusedRequest.row.id]?.held?.until
    : undefined;
  const clockExpiry =
    activeClock && !pickExpired
      ? (localClock ?? deadlineOf(activeClock, focus?.receivedAt))
      : localClock;

  const clearFocus = () => {
    focusSequence.current++;
    setFocus(undefined);
    setFocusError(undefined);
  };
  const rerunFocus = () => {
    clearFocus();
    setFocusAttempt((before) => before + 1);
  };

  const hasResultReview =
    !!selected &&
    "row" in selected &&
    !!selected.row.words &&
    "headline" in selected.row.words;
  const hideReview = useEffectEvent(clearFocus);
  const resumeReview = useEffectEvent(rerunFocus);
  useLayoutEffect(() => {
    if (!hasResultReview) return;
    // eslint-disable-next-line react-hooks/set-state-in-effect -- Restored Activity state must clear before paint.
    hideReview();
    return watchReadReturn(
      () => {
        flushSync(hideReview);
      },
      () => {
        flushSync(resumeReview);
      },
    );
  }, [hasResultReview]);

  const refreshAtDeadline = useEffectEvent(() => {
    if (!latest.current.matches) return;
    rerunFocus();
    void refresh(latest.current.filters);
  });

  const heldOptionEntries = Object.entries(heldOptionIds);
  if (heldOptionEntries.length) {
    const allRequestRows = [
      ...(current.waiting?.items ?? []),
      ...(current.waiting?.also_decide ?? []),
      ...(current.waiting?.resolved ?? []),
      ...current.items.flatMap((item) => ("row" in item ? [item.row] : [])),
    ];
    const resolvedHeld: string[] = [];
    const undoneHeld: string[] = [];
    for (const [id, entry] of heldOptionEntries) {
      if (localDecision[id]?.held) continue;
      const row =
        focusedRequest?.row.id === id
          ? focusedRequest.row
          : allRequestRows.find((item) => item.id === id);
      if (row?.state === "resolved") resolvedHeld.push(id);
      else if (
        row?.state === "open" &&
        row.hold?.state !== "held" &&
        current !== entry.origin
      )
        undoneHeld.push(id);
    }
    if (resolvedHeld.length || undoneHeld.length) {
      const doneSet = new Set([...resolvedHeld, ...undoneHeld]);
      setHeldOptionIds((before) =>
        Object.fromEntries(
          Object.entries(before).filter(([key]) => !doneSet.has(key)),
        ),
      );
      if (resolvedHeld.length) {
        setFinalizedOptionIds(
          (before) => new Set([...before, ...resolvedHeld]),
        );
        setAnswerSent((before) => ({
          ...before,
          ...Object.fromEntries(
            resolvedHeld.map((id) => [id, { text: undefined }]),
          ),
        }));
      }
      if (undoneHeld.length) {
        const undoneSet = new Set(undoneHeld);
        setAnswerSent((before) =>
          Object.fromEntries(
            Object.entries(before).filter(
              ([key, value]) =>
                !(undoneSet.has(key) && value.text === undefined),
            ),
          ),
        );
      }
    }
  }
  useEffect(() => {
    for (const id of finalizedOptionIds) clearMemoryDraft(inboxOwner, id);
  }, [finalizedOptionIds, inboxOwner]);

  useEffect(() => {
    if (!clockExpiry || !clockRow) return;
    const generation = focusSequence.current;
    const timer = setTimeout(
      () => {
        if (generation !== focusSequence.current) return;
        if (activeDeadline)
          setExpiredPick({ row: clockRow, deadline: activeDeadline });
        setLocalDecision((before) =>
          Object.fromEntries(
            Object.entries(before).filter(([id]) => id !== clockRow),
          ),
        );
        refreshAtDeadline();
      },
      Math.max(0, clockExpiry - Date.now()),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [activeDeadline, clockExpiry, clockRow, focusAttempt]);

  const focusedUpdate = detail?.kind === "update" ? detail : undefined;
  const shownTarget =
    detail?.kind === "request"
      ? detail.row.resolution?.not_me
      : focusedUpdate?.update.not_me;
  const shownHold =
    shownTarget?.operation === "not_me_request" && shownTarget.state === "held"
      ? shownTarget.hold
      : undefined;
  const localHold =
    reversalHold &&
    reversalHold.row === selectedId &&
    !lostSelectedSpace &&
    (!detail ||
      (shownTarget &&
        shownTarget.state !== "voided" &&
        (!shownHold ||
          reversalHold.target.hold.deadline === shownHold.deadline) &&
        sameReversal(reversalHold.target, shownTarget)))
      ? reversalHold
      : undefined;
  if (reversalHold && reversalHold.row === selectedId && !localHold)
    setReversalHold(undefined);
  const timedReversal = useMemo(() => {
    if (!selectedId) return;
    if (shownHold && shownTarget) {
      const shownUntil = deadlineOf(shownHold, focus?.receivedAt);
      return {
        row: selectedId,
        target: shownTarget,
        deadline: shownHold.deadline,
        until:
          localHold && sameReversal(localHold.target, shownTarget)
            ? Math.min(localHold.until, shownUntil)
            : shownUntil,
      };
    }
    if (localHold)
      return { ...localHold, deadline: localHold.target.hold.deadline };
  }, [focus?.receivedAt, localHold, selectedId, shownHold, shownTarget]);

  const reversalExpired =
    timedReversal &&
    expiredReversal?.row === timedReversal.row &&
    expiredReversal.deadline === timedReversal.deadline &&
    sameReversal(expiredReversal.target, timedReversal.target);
  const activeReversal = reversalExpired ? undefined : timedReversal;
  const [expiredHoldAt, setExpiredHoldAt] = useState(0);
  const holdDeadlines = [
    ...(clockExpiry !== undefined ? [clockExpiry] : []),
    ...Object.values(localDecision).flatMap(({ held }) =>
      held ? [held.until] : [],
    ),
    ...(activeReversal ? [activeReversal.until] : []),
    ...(reversalHold ? [reversalHold.until] : []),
  ];
  const nextHoldUntil = holdDeadlines.reduce<number | undefined>(
    (soonest, until) =>
      until > expiredHoldAt && (soonest === undefined || until < soonest)
        ? until
        : soonest,
    undefined,
  );
  useEffect(() => {
    if (nextHoldUntil === undefined) return;
    const timer = setTimeout(
      () => {
        setExpiredHoldAt(Math.max(Date.now(), nextHoldUntil));
      },
      Math.max(0, nextHoldUntil - Date.now()),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [nextHoldUntil]);
  const holdMove = useContext(HoldMove);
  const keepingWork = nextHoldUntil !== undefined || failedWrites.length > 0;
  useEffect(
    () => (keepingWork ? holdMove() : undefined),
    [keepingWork, holdMove],
  );

  useEffect(() => {
    if (!activeReversal) return;
    const generation = focusSequence.current;
    const timer = setTimeout(
      () => {
        if (generation !== focusSequence.current) return;
        setExpiredReversal(activeReversal);
        setReversalHold((before) =>
          before?.row === activeReversal.row &&
          before.target.hold.deadline === activeReversal.deadline &&
          sameReversal(before.target, activeReversal.target)
            ? undefined
            : before,
        );
        refreshAtDeadline();
      },
      Math.max(0, activeReversal.until - Date.now()),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [activeReversal, focusAttempt]);

  function changeFilters(next: InboxFilters) {
    void leaveBackStep().then(() => {
      const url = new URL(window.location.href);
      const keys = {
        view: next.tab === "all" ? "all" : undefined,
        sort: next.order === "default" ? undefined : next.order,
        kind: next.kind,
        space: next.space,
      };
      for (const [key, value] of Object.entries(keys)) {
        if (value) url.searchParams.set(key, value);
        else url.searchParams.delete(key);
      }
      url.searchParams.delete("request");
      window.history.replaceState(null, "", url);
      setRechecking(undefined);
      setRecheckError(undefined);
      writeMemoryInboxSelection(scope.viewer, scope.namespaceId, undefined);
      select(undefined);
      void refresh(next, true);
    });
  }

  async function loadPage(
    cursor: InboxCursor | undefined,
    setState: (state: Older) => void,
    merge: (base: InboxData, page: InboxPageData) => InboxData,
  ) {
    const window = latest.current;
    if (
      !window.matches ||
      window.origin !== data ||
      !cursor ||
      windowRead.current
    )
      return;
    const generation = sequence.current;
    windowRead.current = "older";
    setState("loading");
    const result = await networkResult(() =>
      olderInbox(scope, window.filters, cursor),
    );
    if (generation !== sequence.current) return;
    windowRead.current = undefined;
    if (!result.ok) {
      setState("error");
      return;
    }
    const current = latest.current;
    publishWindow({ ...current, data: merge(current.data, result.value) });
    setState(
      result.value.cursor ||
        result.value.newWorkCursor ||
        result.value.alsoDecideHasMore
        ? "idle"
        : "done",
    );
    return result.value;
  }

  function loadOlder() {
    void loadPage(latest.current.data.cursor, setOlder, appendPage);
  }

  function loadNewWork() {
    const cursor = latest.current.data.newWorkCursor;
    void loadPage(
      cursor ? { tab: "new", cursor } : undefined,
      setNewOlder,
      appendNewWork,
    );
  }

  async function loadAlsoDecide() {
    let cursor = latest.current.data.alsoDecideCursor;
    const before = new Set(
      latest.current.data.waiting?.also_decide.map(({ id }) => id),
    );
    while (latest.current.data.alsoDecideHasMore || cursor) {
      const next = await loadPage(
        { tab: "also", cursor },
        setAlsoOlder,
        appendAlsoDecide,
      );
      if (!next) return;
      if (next.alsoDecide?.some(({ id }) => !before.has(id))) return;
      cursor = next.alsoDecideCursor;
      if (!cursor) return;
    }
  }

  function recordError(row: string, detail?: ClientText) {
    setErrors((before) =>
      detail
        ? { ...before, [row]: detail }
        : Object.fromEntries(
            Object.entries(before).filter(([id]) => id !== row),
          ),
    );
  }

  function clearRefusal(row: string) {
    recordError(row);
    setReceipt(undefined);
  }

  async function send(accepted: Accepted) {
    if (accepted.pending) return false;
    accepted.pending = true;
    const { intent, key, row } = accepted;
    clearRefusal(row);
    try {
      const response = await networkResult(
        async (): Promise<InboxSubmission> => {
          if (!accepted.execute) {
            const prepared = await prepare(intent, key);
            if (!prepared.ok) return prepared;
            if ("kind" in prepared.value)
              return { ok: true, value: prepared.value };
            accepted.execute = prepared.value.execute;
          }
          return accepted.execute();
        },
      );
      if (!response.ok) {
        if (response.code === "unavailable") {
          const failure = {
            accepted,
            detail: {
              kind: "unavailable" as const,
              messageKey: response.messageKey,
              detail: response.detail,
            },
          };
          setFailedWrites((previous) =>
            previous.some((item) => item.accepted === accepted)
              ? previous.map((item) =>
                  item.accepted === accepted ? failure : item,
                )
              : [...previous, failure],
          );
          return false;
        }
        const problem: ClientText = {
          kind: "refusal",
          messageKey: response.messageKey,
          detail: response.detail,
          fieldErrors:
            "fieldErrors" in response ? response.fieldErrors : undefined,
          fallback: "web.catchUp.inbox.saveFailed",
          brand: true,
        };
        recordError(row, problem);
        setReceipt({ row, message: problem, refused: true });
        acceptedWrites.current.delete(accepted);
        setFailedWrites((previous) =>
          previous.filter((item) => item.accepted !== accepted),
        );
        if (
          refreshErrorCodes.has(response.code) ||
          (intent.kind === "decision" &&
            (intent.operation === "approve_knowledge" ||
              intent.operation === "decline_knowledge" ||
              intent.operation === "dismiss_knowledge"))
        )
          void refresh(latest.current.filters);
        return false;
      }
      acceptedWrites.current.delete(accepted);
      setFailedWrites((previous) =>
        previous.filter((item) => item.accepted !== accepted),
      );
      accepted.respond(response.value);
      return true;
    } catch (error) {
      acceptedWrites.current.delete(accepted);
      setFailedWrites((previous) =>
        previous.filter((item) => item.accepted !== accepted),
      );
      throw error;
    } finally {
      accepted.pending = false;
    }
  }

  function accept(
    intent: InboxIntent,
    row: string,
    respond: Accepted["respond"],
  ) {
    const earlier = [...acceptedWrites.current].filter(
      (accepted) => accepted.row === row,
    );
    const same = earlier.find((accepted) =>
      sameSubmission(accepted.intent, intent),
    );
    if (same) {
      if (same.pending || intent.kind !== "decision")
        return Promise.resolve(false);
      same.respond = respond;
      return send(same);
    }
    const rivals = earlier.filter((accepted) =>
      replaces(intent, accepted.intent),
    );
    // A send still out may yet be recorded, so no other words follow it.
    if (rivals.some((accepted) => accepted.pending))
      return Promise.resolve(false);
    if (rivals.length) {
      rivals.forEach((failed) => acceptedWrites.current.delete(failed));
      setFailedWrites((previous) =>
        previous.filter((item) => !rivals.includes(item.accepted)),
      );
    }
    const accepted = {
      intent,
      key: newIdempotencyKey(),
      row,
      respond,
      pending: false,
    };
    acceptedWrites.current.add(accepted);
    return send(accepted);
  }

  function scoped(subject: InboxSubject, id: string, spaceId?: string) {
    return (
      subject.namespaceId === scope.namespaceId &&
      subject.id === id &&
      subject.spaceId === spaceId
    );
  }

  function decisionIntent(
    subject: InboxSubject,
    binding: InboxDecisionBinding,
    fields: Extract<InboxIntent, { kind: "decision" }>["fields"],
    undo?: boolean,
  ) {
    const row =
      focusedRequest?.row ??
      (undo && selected && "row" in selected ? selected.row : undefined);
    if (
      !row ||
      (focusedRequest && !focusedRequest.canDecide) ||
      !scoped(subject, row.id, row.space?.id)
    )
      return;
    const decision = exactDecision(row, binding);
    if (!decision || !operationVerb(decision.operation)) return;
    return {
      kind: "decision" as const,
      request: asRequestAddress(row),
      operation: decision.operation as InboxOperation,
      targetId: row.target?.id ?? row.id,
      bound: decision.bound,
      fields,
      undo,
    };
  }

  async function restartGoal(intent: GoalIntent) {
    setGoalConsent(undefined);
    const source = selectedRef.current;
    if (!source || itemId(source) !== intent.request.id) {
      setReceipt({
        row: intent.request.id,
        message: { kind: "key", key: "web.catchUp.inbox.confirmationChanged" },
        refused: false,
      });
      return;
    }
    const generation = focusSequence.current;
    const fresh = await networkResult(() =>
      focusInbox(scope, { request: intent.request }),
    );
    if (generation !== focusSequence.current || source !== selectedRef.current)
      return;
    const read =
      fresh.ok && fresh.value.kind === "request" ? fresh.value : undefined;
    if (read) setFocus({ source, detail: read, receivedAt: Date.now() });
    const current = read?.row.decisions.find(
      (operation) =>
        operation.operation === "confirm_goal" &&
        operation.bound.goal === intent.goal,
    );
    if (!fresh.ok) {
      setFocusError({
        source,
        detail: {
          kind: "refusal",
          messageKey: fresh.messageKey,
          detail: fresh.detail,
          fallback: "web.catchUp.inbox.focusUnavailable",
        },
      });
      return;
    }
    const revision = current?.bound.revision;
    if (
      !read?.canDecide ||
      !current ||
      requiresInboxHandoff(current) ||
      typeof revision !== "number"
    ) {
      setReceipt({
        row: intent.request.id,
        message: { kind: "key", key: "web.catchUp.inbox.confirmationChanged" },
        refused: false,
      });
      return;
    }
    await beginGoal({ ...intent, revision }, true);
  }

  function beginGoal(intent: GoalIntent, refreshed = false) {
    return accept(intent, intent.request.id, (result) => {
      if (result.kind === "goal-preview") {
        setGoalConsent({ intent, preview: result.preview });
      } else if (result.kind === "goal-changed") {
        if (refreshed)
          recordError(intent.request.id, {
            kind: "key",
            key: "web.catchUp.inbox.checksChangedAgain",
          });
        else void restartGoal(intent);
      } else if (
        result.kind === "write" &&
        result.value.outcome === "waiting"
      ) {
        setReceipt({
          row: intent.request.id,
          message:
            result.value.detail !== undefined
              ? { kind: "raw", text: result.value.detail }
              : { kind: "key", key: "web.catchUp.inbox.confirmationWaiting" },
          refused: false,
        });
        void refresh(latest.current.filters);
      }
    });
  }

  function finishGoal(consent: GoalConsent) {
    if (
      sendingPreview ||
      consent.preview.checks.some(({ state }) => state === "claimed_pass")
    )
      return;
    setSendingPreview(true);
    void accept(
      { ...consent.intent, kind: "goal-confirm", preview: consent.preview },
      consent.intent.request.id,
      (result) => {
        if (result.kind === "goal-changed") {
          void restartGoal(consent.intent);
        } else if (result.kind === "write") {
          setGoalConsent(undefined);
          setReceipt({
            row: consent.intent.request.id,
            message:
              result.value.detail !== undefined
                ? { kind: "raw", text: result.value.detail }
                : {
                    kind: "key",
                    key:
                      result.value.outcome === "done"
                        ? "web.catchUp.inbox.confirmedAchieved"
                        : "web.catchUp.inbox.confirmationWaiting",
                  },
            refused: false,
          });
          void refresh(latest.current.filters);
        }
      },
    ).finally(() => {
      setSendingPreview(false);
    });
  }

  async function decide(
    subject: InboxSubject,
    binding: InboxDecisionBinding,
    answer: string,
    details?: DecisionDetails,
  ) {
    const raw = details?.reasonText ?? details?.reason;
    const choice = details?.reasonChoice;
    let fields: Extract<InboxIntent, { kind: "decision" }>["fields"];
    switch (binding.operation) {
      case "answer_request":
        fields = details?.pickedOptionId
          ? { option: details.pickedOptionId }
          : { text: answer };
        break;
      case "answer_goal":
        fields = { answer };
        break;
      case "return_task":
        fields = {
          reason: raw,
          tag:
            choice === "incomplete"
              ? "incomplete"
              : choice === "evidence"
                ? "needs_evidence"
                : choice === "errors"
                  ? "has_errors"
                  : undefined,
        };
        break;
      case "decline_task":
        if (choice === "unneeded") fields = { reason: "not_needed" };
        else if (choice === "approach") fields = { reason: "wrong_approach" };
        else if (
          choice === "duplicate" &&
          raw &&
          /^T-[1-9][0-9]*$/u.test(raw.toUpperCase())
        )
          fields = { reason: "duplicate", ofKey: raw.toUpperCase() };
        else return;
        break;
      case "decline_knowledge":
        fields = {
          reason:
            choice === "untrue"
              ? "not_true"
              : choice === "place"
                ? "wrong_place"
                : choice === "unneeded"
                  ? "not_needed"
                  : choice === "duplicate"
                    ? "duplicate"
                    : undefined,
          duplicateKey: choice === "duplicate" ? raw?.toUpperCase() : undefined,
          text: choice === "duplicate" ? undefined : raw || undefined,
        };
        break;
      default:
        fields = { reason: raw };
    }
    const intent = decisionIntent(subject, binding, fields);
    if (!intent) return;
    if (intent.operation === "confirm_goal") {
      const { request, bound } = intent;
      if (
        request.space &&
        typeof bound.goal === "string" &&
        typeof bound.revision === "number"
      ) {
        await beginGoal({
          kind: "goal-preview",
          request: { ...request, space: request.space },
          goal: bound.goal,
          revision: bound.revision,
        });
      }
      return;
    }
    let applied: InboxDecisionResult | undefined;
    await accept(intent, subject.id, (result) => {
      if (result.kind !== "write") return;
      const { value } = result;
      if (value.outcome !== "done") {
        setReceipt({
          row: subject.id,
          message:
            value.detail !== undefined
              ? { kind: "raw", text: value.detail }
              : {
                  kind: "key",
                  key:
                    value.outcome === "waiting"
                      ? "web.catchUp.inbox.decisionWaiting"
                      : "web.catchUp.inbox.someRecorded",
                },
          refused: false,
        });
        void refresh(latest.current.filters);
        return;
      }
      const hold = value.hold;
      const verb =
        (focusedRequest?.row
          ? verbForRequest(focusedRequest.row, intent.operation)
          : operationVerb(intent.operation)) ?? t("web.catchUp.inbox.recorded");
      const outcome: Outcome =
        intent.operation === "not_yet_goal"
          ? goalOutcome(t, intent.operation, {
              you: true,
              channel: "web",
              channel_code: "web",
              reason: raw,
            })
          : {
              verb,
              answer: hold?.kind === "pick" ? hold.option.label : answer,
            };
      if (hold?.kind === "pick") {
        const held = {
          outcome,
          held: { until: deadlineOf(hold) },
          undo: binding,
        };
        applied = held;
        setLocalDecision((before) => ({ ...before, [subject.id]: held }));
        setHeldOptionIds((before) => ({
          ...before,
          [subject.id]: { origin: latest.current.data },
        }));
      } else {
        if (intent.operation === "answer_request") {
          const sentText = details?.pickedOptionId ? undefined : answer.trim();
          if (sentText === undefined) clearMemoryDraft(inboxOwner, subject.id);
          else clearMemoryDraftIfMatches(inboxOwner, subject.id, sentText);
          setAnswerSent((before) => ({
            ...before,
            [subject.id]: { text: sentText },
          }));
        }
        const taskDecision =
          intent.operation === "accept_task" ||
          intent.operation === "return_task" ||
          intent.operation === "decline_task";
        const terminal = {
          outcome: {
            ...outcome,
            message:
              outcome.message ?? (taskDecision ? undefined : value.detail),
          },
        };
        if (
          intent.operation === "approve_knowledge" ||
          intent.operation === "decline_knowledge" ||
          intent.operation === "dismiss_knowledge"
        ) {
          const state =
            intent.operation === "approve_knowledge"
              ? "approved"
              : intent.operation === "dismiss_knowledge"
                ? "dismissed"
                : "declined";
          const review =
            focusedRequest?.row.id === subject.id &&
            focusedRequest.review &&
            "value" in focusedRequest.review
              ? focusedRequest.review.value
              : undefined;
          const proposal =
            review?.kind === "knowledge"
              ? review.proposals.find(
                  ({ id, change }) =>
                    id === binding.targetId &&
                    (intent.operation === "dismiss_knowledge" ||
                      change.hash === binding.version),
                )
              : undefined;
          if (proposal && review?.kind === "knowledge")
            setSettledProposals((previous) => ({
              ...previous,
              [subject.id]: {
                ...previous[subject.id],
                [proposal.id]: {
                  ...proposal,
                  state,
                  ...(review.entries ? { entries: review.entries } : {}),
                },
              },
            }));
          setReceipt({
            row: subject.id,
            message:
              value.detail !== undefined
                ? { kind: "raw", text: value.detail }
                : { kind: "key", key: "web.catchUp.inbox.decisionRecorded" },
            refused: false,
          });
        } else applied = terminal;
      }
      void refresh(latest.current.filters);
    });
    return applied;
  }

  function retryWrite(accepted: Accepted) {
    if (sendingPreview) return;
    setSendingPreview(true);
    void send(accepted).finally(() => {
      setSendingPreview(false);
    });
  }

  function reverse(
    next: Omit<Preview, "items" | "changed">,
    phase: "preview" | "confirm" | "hold" | "undo",
    items?: unknown[],
  ) {
    const { row, target, source, space } = next;
    return accept(
      { kind: "not-me", source, target, space, phase, preview: items },
      row,
      (result) => {
        if (result.kind === "preview" || result.kind === "preview-changed") {
          if (result.items)
            setPreview({
              ...next,
              items: result.items,
              changed: result.kind === "preview-changed",
            });
          else {
            setPreview(undefined);
            void reverse(next, "preview");
          }
        } else if (result.kind === "write" && result.value.outcome === "done") {
          const hold = result.value.hold;
          setPreview(undefined);
          if (
            hold?.kind === "not_me" &&
            hold.state === "held" &&
            target.operation === "not_me_request"
          )
            setReversalHold({
              row,
              target: {
                ...target,
                mode: "hold",
                state: "held",
                hold: { ...hold, state: "held" },
              },
              until: deadlineOf(hold),
            });
          else setReversalHold(undefined);
          const selected = selectedRef.current;
          if (selected && itemId(selected) === row) rerunFocus();
          if (phase !== "hold") void refresh(latest.current.filters);
        }
      },
    );
  }

  function reversal(
    subject: InboxSubject,
    binding: InboxDecisionBinding,
    undo: boolean,
  ) {
    const space =
      detail?.kind === "request"
        ? detail.row.space
        : detail?.kind === "update"
          ? detail.update.space
          : undefined;
    if (
      !selected ||
      !scoped(subject, itemId(selected), space?.id) ||
      !detail?.navigation ||
      !routeIsVisible(detail.navigation, "inbox") ||
      (detail.kind === "update" && !canReverseUpdate(detail))
    )
      return;
    const currentTarget =
      detail.kind === "update"
        ? detail.update.not_me
        : [
            detail.row.resolution?.not_me,
            detail.row.acknowledged?.not_me,
            ...detail.row.hand_offs.map(({ not_me }) => not_me),
          ].find((target) => {
            if (!target) return false;
            const exact = reversalBinding(target);
            return (
              exact.operation === binding.operation &&
              exact.targetId === binding.targetId &&
              exact.version === binding.version
            );
          });
    const target =
      activeReversal?.row === subject.id
        ? activeReversal.target
        : currentTarget;
    if (
      !target ||
      target.state !== (undo ? "held" : "available") ||
      (undo && reversalExpired && sameReversal(timedReversal.target, target))
    )
      return;
    const exact = reversalBinding(target);
    if (
      exact.operation !== binding.operation ||
      exact.version !== binding.version ||
      exact.targetId !== binding.targetId
    )
      return;
    return reverse(
      {
        source: readFocus(selected),
        target,
        space: space ?? null,
        row: subject.id,
      },
      undo
        ? "undo"
        : target.operation === "not_me_request" && target.mode === "hold"
          ? "hold"
          : "preview",
    );
  }

  function mark(subject: InboxSubject, read?: boolean) {
    if (subject.namespaceId !== scope.namespaceId) return Promise.resolve();
    // A New for you row stands for every unread result of its task.
    const task = current.newWork?.find(
      ({ id }) => id === subject.id,
    )?.record_id;
    return accept(
      {
        kind: "mark",
        body:
          read === undefined
            ? { through: subject.id }
            : read && task
              ? { task }
              : { update: subject.id, read },
      },
      read === undefined ? "mark-all" : subject.id,
      () => {
        if (read === undefined) return void refresh(latest.current.filters);
        setReadOverrides((before) => ({ ...before, [subject.id]: read }));
        // The shell's Inbox dot counts finished tasks, which only the server knows.
        if (read && task) refreshPage();
      },
    ).then((ok) => {
      if (!ok) throw new Error("Inbox write refused");
    });
  }

  async function undo(subject: InboxSubject, binding: InboxDecisionBinding) {
    const intent = decisionIntent(subject, binding, {}, true);
    if (!intent) throw new Error("The held choice is unavailable");
    const ok = await accept(intent, subject.id, () => {
      setLocalDecision((before) =>
        Object.fromEntries(
          Object.entries(before).filter(([id]) => id !== subject.id),
        ),
      );
      setHeldOptionIds((before) =>
        subject.id in before
          ? Object.fromEntries(
              Object.entries(before).filter(([id]) => id !== subject.id),
            )
          : before,
      );
      setAnswerSent((before) =>
        subject.id in before
          ? Object.fromEntries(
              Object.entries(before).filter(([id]) => id !== subject.id),
            )
          : before,
      );
      void refresh(latest.current.filters);
    });
    if (!ok) throw new Error("Inbox write refused");
  }

  const nav = {
    pageRoutes,
    released: frame.released,
    permissions,
    restrictedTo: frame.restrictedTo,
    namespace: scope.namespace,
    spaces: frame.spaces,
    onNavigate: navigate,
  };
  const time = current.readAt;
  const viewRow = (raw: InboxRequest) =>
    requestView(
      t,
      locale,
      focusedRequest?.row.id === raw.id ? focusedRequest.row : raw,
      scope,
      time,
      focusedRequest?.row.id === raw.id ? focusedRequest : undefined,
      reader,
      displayTimeZone,
    );
  const outcomeOf = (row: InboxRequest) => resolutionOutcome(t, row, reader);
  const actualRow = (raw: InboxRequest) =>
    focusedRequest?.row.id === raw.id ? focusedRequest.row : raw;
  const outcomes: Record<string, Outcome | undefined> = {};
  const heldPicks: Record<string, HeldPick | undefined> = {};
  const canDecide = focusedRequest?.canDecide;
  const decisionPolicy =
    canDecide && focusedRequest.row.state === "open"
      ? decisionActions(
          focusedRequest.row,
          focusedRequest.review && "value" in focusedRequest.review
            ? focusedRequest.review.value
            : undefined,
        )
      : undefined;
  if (focusedRequest && decisionPolicy) {
    const hold =
      activeClock?.kind === "pick" && !pickExpired ? activeClock : undefined;
    const binding = decisionPolicy.inline?.Answered;
    if (hold && binding) {
      decisionPolicy.undo = binding;
      outcomes[focusedRequest.row.id] = {
        verb: "Answered",
        answer: hold.option.label,
      };
      heldPicks[focusedRequest.row.id] = {
        until: localClock ?? deadlineOf(hold, focus?.receivedAt),
      };
    }
  }

  const spaces = Object.fromEntries(
    frame.spaces.map(({ id, name, href }) => [id, { name, href }]),
  );
  const updateRows = allRows.flatMap((item) =>
    "update" in item ? [item.update] : [],
  );
  const newest = query.order === "oldest" ? updateRows.at(-1) : updateRows[0];
  const newWork = current.newWork ?? [];
  const unread = new Set(
    [...updateRows, ...newWork]
      .filter(({ id, read }) => !(readOverrides[id] ?? read))
      .map(({ id }) => id),
  );
  function showUpdate(
    update: Extract<InboxItem, { update: unknown }>["update"],
  ) {
    const show =
      focusedUpdate?.update.id === update.id ? focusedUpdate : undefined;
    return withReversal(
      updateActivity(
        update,
        time,
        webBase,
        show && {
          ...show,
          navigation: show.navigation
            ? withPages(show.navigation)
            : show.navigation,
        },
        t,
        reader,
      ),
      show?.update.not_me,
      Boolean(show && canReverseUpdate(show)),
    );
  }
  function withReversal(
    act: ReturnType<typeof requestRowActivity>,
    shown: NotMe | null | undefined,
    canReverse: boolean,
  ) {
    const expired =
      expiredReversal?.row === act.id &&
      shown?.state === "held" &&
      shown.hold.deadline === expiredReversal.deadline &&
      sameReversal(shown, expiredReversal.target);
    if ((timedReversal?.row === act.id || expired) && act.receipt)
      act.receipt = {
        ...act.receipt,
        takeBack: undefined,
        undoTakeBack:
          activeReversal?.row === act.id && canReverse
            ? reversalBinding(activeReversal.target)
            : undefined,
      };
    return act;
  }
  function showRequest(row: InboxRequest) {
    const actual = actualRow(row);
    const canReverse =
      focusedRequest?.row.id === row.id && focusedRequest.canDecide;
    return withReversal(
      requestRowActivity(
        actual,
        viewRow(row),
        time,
        canReverse,
        outcomeOf(actual),
        t,
        reader,
      ),
      actual.resolution?.not_me,
      canReverse,
    );
  }
  const updates = allRows.map((item) =>
    "update" in item ? showUpdate(item.update) : showRequest(item.row),
  );
  const newWorkRows = newWork.map((update) => ({
    ...showUpdate(update),
    href:
      update.space && update.record_key
        ? routePath("task", {
            namespace: scope.namespace,
            space: update.space.slug,
            key: update.record_key,
          })
        : undefined,
  }));
  // The offer to connect gives way to a request resolved today; what follows a connection stays.
  const offer = connect?.state.kind === "card";
  const dayOf = (at: number) =>
    activityTime(locale, time, (time - at) / 60_000, displayTimeZone).day;
  const resolvedToday = resolved.some(
    ({ resolution }) =>
      resolution && dayOf(Date.parse(resolution.resolved_at)) === dayOf(time),
  );
  const resolvedRows = resolved.map((row) => {
    const actual = actualRow(row);
    outcomes[row.id] = outcomeOf(actual);
    return showRequest(row);
  });
  for (const item of allRows)
    if ("row" in item && item.row.state === "resolved")
      outcomes[item.row.id] = outcomeOf(actualRow(item.row));
  const focusedRow = focusedRequest?.row;
  const focusedProvenance: ProvenanceSegment[] = focusedRow
    ? focusedRow.asker.kind === "agent"
      ? [
          {
            kind: "agent",
            name: agentName(
              t,
              focusedRow.asker.name,
              focusedRow.asker.sponsor,
              reader,
            ),
            bareName: focusedRow.asker.name,
            harness: focusedRow.asker.vendor
              ? { harness: focusedRow.asker.vendor.name }
              : undefined,
          },
        ]
      : [{ kind: "text", text: focusedRow.asker.name ?? "" }]
    : [];
  const history =
    focusedRow &&
    [
      ...focusedRow.hand_offs.map((entry) => {
        const reason =
          entry.reason && Object.hasOwn(handOffReasonKeys, entry.reason)
            ? t(
                handOffReasonKeys[
                  entry.reason as keyof typeof handOffReasonKeys
                ],
              )
            : entry.reason;
        const from = entry.from?.name;
        const to = entry.to?.name;
        const text =
          from && to && reason
            ? t("web.catchUp.inbox.handOffChangeReason", { from, to, reason })
            : from && to
              ? t("web.catchUp.inbox.handOffChange", { from, to })
              : from && reason
                ? t("web.catchUp.inbox.handOffFromReason", { from, reason })
                : to && reason
                  ? t("web.catchUp.inbox.handOffToReason", { to, reason })
                  : ([from, to, reason].find(Boolean) ?? "");
        return {
          at: entry.at,
          label:
            entry.kind === "hand_off"
              ? t("web.catchUp.inbox.handedOff")
              : entry.kind === "reassigned"
                ? t("web.catchUp.inbox.reassigned")
                : t("web.catchUp.inbox.passedOn"),
          actor: entry.by?.name,
          text,
          channel: undefined,
          target: entry.not_me,
        };
      }),
      ...(focusedRow.acknowledged
        ? [
            {
              at: focusedRow.acknowledged.by,
              label: t("web.catchUp.inbox.seen"),
              actor: undefined,
              text: t("web.catchUp.inbox.seenBy", {
                day: activityTime(
                  locale,
                  time,
                  (time - Date.parse(focusedRow.acknowledged.by)) / 60_000,
                  displayTimeZone,
                ).day,
              }),
              channel: focusedRow.acknowledged.relayed
                ? t("web.catchUp.inbox.relayed")
                : undefined,
              target: focusedRow.acknowledged.not_me,
            },
          ]
        : []),
    ].map(({ at, label, actor, text, channel, target }, index) => ({
      id: focusedRow.id,
      receiptKey: `${focusedRow.id}:${String(index)}:${at}`,
      actor,
      space: focusedRow.space?.id,
      note: "",
      minutes: (time - Date.parse(at)) / 60_000,
      after:
        target?.state === "voided"
          ? t("web.catchUp.inbox.takenBackBy", {
              name: `\u2068${target.voided_by.name}\u2069`,
            })
          : undefined,
      receipt: {
        verb: label,
        text,
        channel: channel ?? "",
        takeBack:
          target?.state === "available" && focusedRequest.canDecide
            ? reversalBinding(target)
            : undefined,
      },
    }));
  const manage = decisionPolicy?.inline;
  const transfer = manage?.Reassigned ?? manage?.["Handed off"];
  const acknowledge = manage?.Acknowledged;
  const timeZone = focusedRequest?.timeZone;
  const eligible = focusedRow?.deciders ?? [];
  const days = timeZone
    ? Array.from({ length: 7 }, (_, index) => {
        const currentDay = formats(locale, timeZone).isoDay(time);
        return new Date(
          Date.parse(currentDay + "T00:00:00Z") + index * 86_400_000,
        )
          .toISOString()
          .slice(0, 10);
      })
    : [];
  const selectedView =
    selection?.position ??
    (rechecking
      ? { id: rechecking.id, section: rechecking.section }
      : selectedId
        ? {
            id: selectedId,
            section:
              query.tab === "all"
                ? ("all" as const)
                : resolved.some(({ id }) => id === selectedId)
                  ? ("resolved" as const)
                  : ("queue" as const),
          }
        : undefined);
  const closedDetail =
    detail?.kind === "closed_request" ? detail.row : undefined;
  const closedUnavailable = closedDetail
    ? {
        [closedDetail.id]: closedRequestNotice(
          t,
          {
            status: closedDetail.state,
            key: closedDetail.key,
            reason: closedDetail.reason,
            cause: closedDetail.cause,
            decided_by: closedDetail.decided_by,
            task: closedDetail.task,
          },
          closedDetail.decided_at
            ? activityTime(
                locale,
                time,
                (time - Date.parse(closedDetail.decided_at)) / 60_000,
                displayTimeZone,
              ).label
            : "",
        ),
      }
    : undefined;
  const editorRow =
    focusedRow ?? (selected && "row" in selected ? selected.row : undefined);
  const editor = !closedDetail &&
    editorRow?.state === "open" &&
    windowState.matches &&
    !lostSelectedSpace &&
    !hideUnverifiedSpace &&
    !(focusError?.source === selected && focusError?.missing) &&
    (focusedRow === undefined || focusedRequest?.canDecide) &&
    (!editorRow.space || permissions.has("read_content")) && {
      id: editorRow.id,
      key: [
        scope.viewer,
        scope.namespaceId,
        query.tab,
        editorRow.space?.id ?? "",
        editorRow.id,
        editorRow.target?.kind ?? "",
        editorRow.target?.id ?? "",
        String(editorRow.target?.version ?? ""),
        editorRow.waits_on?.id ?? "",
      ]
        .map((value) => `${String(value.length)}:${value}`)
        .join(""),
      ready: focusedRow,
    };
  const focusedActivity =
    !matched &&
    !lostSelectedSpace &&
    !hideUnverifiedSpace &&
    selection &&
    selected &&
    !(focusError?.source === selected && focusError.missing)
      ? "row" in selected
        ? showRequest(selected.row)
        : showUpdate(selected.update)
      : undefined;
  if (
    focusedActivity?.updateId &&
    !(readOverrides[focusedActivity.id] ?? !focusedActivity.unread)
  )
    unread.add(focusedActivity.id);
  if (focusedRequest?.row.state === "resolved")
    outcomes[focusedRequest.row.id] = outcomeOf(focusedRequest.row);
  const receiptTrails = Object.fromEntries(
    [
      ...rows.flatMap((item) => ("row" in item ? [item.row] : [])),
      ...(focusedRow ? [focusedRow] : []),
    ].flatMap((raw) => {
      const row = actualRow(raw);
      const trail = questionReceiptTrail(
        locale,
        row,
        time,
        scope,
        webBase,
        displayTimeZone,
        focusedRow === row ? focusedRequest : undefined,
      );
      return trail ? [[row.id, trail]] : [];
    }),
  );
  const serverHead = waiting?.head;
  const head = serverHead && {
    alsoDecide: waiting.also_decide_count,
    resolved: waiting.resolved_today_count,
  };
  const failedGoal = goalConsent
    ? failedWrites.findLast(
        ({ accepted: { intent, row } }) =>
          intent.kind === "goal-confirm" &&
          row === goalConsent.intent.request.id &&
          intent.preview.revision === goalConsent.preview.revision,
      )
    : undefined;
  const failedReversal = preview
    ? failedWrites.findLast(
        ({ accepted: { intent, row } }) =>
          intent.kind === "not-me" &&
          intent.phase === "confirm" &&
          row === preview.row &&
          sameReversal(intent.target, preview.target) &&
          samePayload(intent.preview, preview.items),
      )
    : undefined;
  const shownErrors = Object.fromEntries(
    Object.entries(errorRows).map(([id, text]) => [id, showText(t, text)]),
  );
  const shownReceipt = receipt && {
    ...receipt,
    message: showText(t, receipt.message),
  };
  let reversalOutcome: WriteOutcome | undefined;
  if (preview && !sendingPreview) {
    const refusal = shownErrors[preview.row];
    if (failedReversal)
      reversalOutcome = {
        kind: "failed",
        message: showText(t, failedReversal.detail),
      };
    else if (refusal) reversalOutcome = { kind: "refused", message: refusal };
    else if (preview.changed)
      reversalOutcome = {
        kind: "refused",
        message: t("web.catchUp.inbox.previewChanged"),
      };
  }
  const restart = () => {
    void refresh(query, !windowState.matches);
  };
  const failedFocus = focusError?.source === selected ? focusError : undefined;
  const reviewError =
    focusedRequest?.review && "retry" in focusedRequest.review
      ? focusedRequest.review
      : undefined;
  const retryFocus =
    selectedId && (failedFocus || reviewError?.retry)
      ? {
          id: selectedId,
          run: rerunFocus,
          detail: failedFocus ? showText(t, failedFocus.detail) : undefined,
        }
      : undefined;
  const verifyingMissing = Boolean(
    windowState.matches &&
    spaceMissingFromDirectory &&
    selected &&
    !lostSelectedSpace &&
    !failedFocus &&
    !confirmedReadable,
  );
  const pendingSelection = rechecking
    ? recheckError?.id === rechecking.id
      ? {
          id: rechecking.id,
          state: "error" as const,
          detail: showText(t, recheckError.detail),
          onRetry: () => {
            setRecheckError(undefined);
            setRecheckAttempt((before) => before + 1);
          },
        }
      : { id: rechecking.id, state: "loading" as const }
    : spaceMissingFromDirectory && selectedId && !lostSelectedSpace
      ? failedFocus && !failedFocus.missing
        ? {
            id: selectedId,
            state: "error" as const,
            detail: showText(t, failedFocus.detail),
            onRetry: rerunFocus,
          }
        : verifyingMissing
          ? { id: selectedId, state: "loading" as const }
          : undefined
      : undefined;
  const recordDialog = goalConsent
    ? {
        id: goalConsent.intent.request.id,
        content: (
          <GoalConfirmationView
            preview={goalConsent.preview}
            phone={phone}
            base={webBase}
            navigation={
              focusedRequest?.row.id === goalConsent.intent.request.id &&
              focusedRequest.navigation
                ? {
                    ...withPages(focusedRequest.navigation),
                    onNavigate: navigate,
                  }
                : { ...nav, spaces: [] }
            }
            spaceId={goalConsent.intent.request.space.id}
            pending={sendingPreview}
            error={
              sendingPreview
                ? undefined
                : failedGoal
                  ? showText(t, failedGoal.detail)
                  : shownErrors[goalConsent.intent.request.id]
            }
            retry={
              failedGoal
                ? () => {
                    retryWrite(failedGoal.accepted);
                  }
                : undefined
            }
            handoff={
              focusedRequest?.row.id === goalConsent.intent.request.id
                ? focusedRequest.handoff
                : undefined
            }
            onConfirm={() => {
              finishGoal(goalConsent);
            }}
            onClose={() => {
              setGoalConsent(undefined);
              clearRefusal(goalConsent.intent.request.id);
            }}
          />
        ),
      }
    : preview
      ? {
          id: preview.row,
          content: (
            <TakeBackDialog
              effects={preview.items.filter((item) => typeof item === "string")}
              phone={phone}
              pending={sendingPreview}
              outcome={reversalOutcome}
              onConfirm={() => {
                if (failedReversal) {
                  retryWrite(failedReversal.accepted);
                  return;
                }
                setSendingPreview(true);
                void reverse(preview, "confirm", preview.items).finally(() => {
                  setSendingPreview(false);
                });
              }}
              onClose={() => {
                setPreview(undefined);
                clearRefusal(preview.row);
              }}
            />
          ),
        }
      : undefined;
  const writeRetries = failedWrites
    .filter((failure) => failure !== failedGoal && failure !== failedReversal)
    .map(({ accepted, detail }) => ({
      id: accepted.row,
      key: accepted.key,
      action: writeWords(t, accepted.intent),
      detail: showText(t, detail),
      disabled: sendingPreview,
      sending: accepted.pending,
      run: () => {
        retryWrite(accepted);
      },
    }));
  const orgActor: KindActor = useMemo(
    () => ({
      name: frame.namespace.name,
      initial: frame.namespace.initial,
      type: "org",
      logo: frame.namespace.logo,
    }),
    [frame.namespace.initial, frame.namespace.logo, frame.namespace.name],
  );
  const orgActors = useMemo(
    () => ({ [frame.namespace.name]: orgActor }),
    [frame.namespace.name, orgActor],
  );
  // A repeat of one take back is the same write.
  const takeBackKeys = useRef(new Map<string, string>());
  async function takeBack(
    change: KnowledgeReview,
  ): Promise<GoalDecisionResult> {
    if (!selectedSpace) return;
    const attempt = `${change.request.id}|${change.id}`;
    const idempotencyKey =
      takeBackKeys.current.get(attempt) ?? newIdempotencyKey();
    takeBackKeys.current.set(attempt, idempotencyKey);
    const result = await takeBackKnowledge(scope, {
      space: selectedSpace.id,
      request: change.request.id,
      proposal: change.id,
      idempotencyKey,
    });
    if (!result.ok && result.code === "unavailable")
      return {
        kind: "unknown",
        message: refusalText(t, result),
      };
    takeBackKeys.current.delete(attempt);
    // A withdrawn request answers only as a link, so the record closes and the list says what happened.
    changeFilters(latest.current.filters);
    setReceipt({
      row: change.request.id,
      message: result.ok
        ? { kind: "key", key: "web.catchUp.inbox.tookChangeBack" }
        : {
            kind: "refusal",
            messageKey: result.messageKey,
            detail: result.detail,
            fallback: "web.catchUp.inbox.takeChangeBackFailed",
            brand: true,
          },
      refused: !result.ok,
      closed: true,
    });
    return undefined;
  }

  const [lostClosed, setLostClosed] = useState(false);
  const lostBanner = lostAccess ? (
    <LostAccessBanner
      message={lostAccess.message}
      onDismiss={() => {
        setLostClosed(true);
      }}
    />
  ) : null;
  const hasOpenBanner =
    Boolean(inboxBanner) || Boolean(lostAccess && !lostClosed);
  const combinedBanner =
    lostBanner && inboxBanner ? (
      <>
        {lostBanner}
        {inboxBanner}
      </>
    ) : (
      (lostBanner ?? inboxBanner)
    );

  const view = (
    <InboxView
      namespaceId={scope.namespaceId}
      navigation={nav}
      webBase={webBase}
      phone={phone}
      tab={query.tab}
      filters={filterSelections(query)}
      filterChoices={inboxFilterChoices(
        t,
        query.tab,
        frame.spaces,
        agentChoices,
        notificationGroups,
        reader,
      )}
      inboxBanner={combinedBanner}
      hasBanner={hasOpenBanner}
      emptyCardIsOffer={offer}
      emptyCardSaysNothingWaiting={
        connect !== undefined &&
        connect.state.kind !== "card" &&
        connect.state.kind !== "next"
      }
      emptyCard={
        connect &&
        !(offer && resolvedToday) && (
          <ConnectAi
            data={connect}
            webBase={webBase}
            released={frame.released}
            restrictedTo={frame.restrictedTo}
            phone={phone}
            route="inbox"
            emptyTitle={inboxEmptyTitle(t, frame.namespace.name)}
            line={inboxEmpty}
            secondary={hasOpenBanner}
          />
        )
      }
      order={query.order}
      selected={selectedView}
      status={
        loading
          ? "loading"
          : !windowState.matches
            ? "list-error"
            : readError || windowState.origin !== data
              ? "stale"
              : "ready"
      }
      requests={windowState.matches ? waitingRows.map(viewRow) : []}
      alsoDecide={windowState.matches ? also.map(viewRow) : []}
      resolved={windowState.matches ? resolvedRows : []}
      updates={windowState.matches ? updates : []}
      newWork={windowState.matches ? newWorkRows : []}
      newWorkTotal={windowState.matches ? current.newWorkTotal : undefined}
      editor={editor || undefined}
      focusedActivity={focusedActivity}
      receiptTrails={receiptTrails}
      outcomes={outcomes}
      heldPicks={heldPicks}
      unavailable={closedUnavailable}
      answerSent={answerSent}
      initialWritten={initialWritten}
      clearedDrafts={clearedDrafts}
      pendingSelection={pendingSelection}
      onDraft={(id, text) => {
        writeMemoryDraft(inboxOwner, id, text);
        const activeSelected = selectedRef.current;
        if (text.trim()) {
          const item =
            activeSelected && itemId(activeSelected) === id
              ? activeSelected
              : rows.find((entry) => itemId(entry) === id);
          if (item && "row" in item) {
            writeMemoryInboxSelection(scope.viewer, scope.namespaceId, {
              id,
              space: item.row.space ? { id: item.row.space.id } : null,
              section:
                query.tab === "all"
                  ? "all"
                  : item.row.state === "resolved"
                    ? "resolved"
                    : "queue",
              addressed: lastAddress.current,
            });
          }
        }
        if (
          text.trim() &&
          selection?.position.id !== id &&
          selected &&
          itemId(selected) === id
        ) {
          select({
            source: selected,
            position: {
              id,
              section:
                query.tab === "all"
                  ? "all"
                  : "row" in selected && selected.row.state === "resolved"
                    ? "resolved"
                    : "queue",
            },
          });
        }
      }}
      recentOutcomes={noHold}
      settledChanges={empty}
      unread={unread}
      spaces={spaces}
      actors={orgActors}
      org={orgActor}
      provenance={focusedRow ? { [focusedRow.id]: focusedProvenance } : empty}
      readTime={(minutes) =>
        activityTime(locale, time, minutes, displayTimeZone)
      }
      count={serverHead?.total ?? frame.counts.waiting}
      head={head}
      markThrough={currentWindow ? newest?.id : undefined}
      errors={shownErrors}
      focusRetry={retryFocus || undefined}
      writeRetries={writeRetries}
      readError={readError && showText(t, readError)}
      receipt={shownReceipt}
      recordDialog={recordDialog}
      detailNavigation={
        selectedId
          ? {
              id: selectedId,
              value: detail?.navigation
                ? withPages(detail.navigation)
                : { ...nav, spaces: [] },
            }
          : undefined
      }
      history={focusedRow && history ? { [focusedRow.id]: history } : undefined}
      management={
        focusedRow && (transfer || acknowledge)
          ? {
              [focusedRow.id]: {
                transfer:
                  transfer &&
                  (transfer.operation === "reassign_request"
                    ? {
                        intent: "reassign",
                        eligible,
                        assignedTo: focusedRow.waits_on?.name ?? "",
                      }
                    : {
                        intent: "hand-off",
                        eligible,
                      }),
                canAcknowledge: Boolean(acknowledge && timeZone),
              },
            }
          : undefined
      }
      answerDays={days}
      onTransfer={async (subject, to, reason) => {
        const intent =
          transfer &&
          eligible.some(({ id }) => id === to) &&
          decisionIntent(subject, transfer, { to, reason });
        if (
          !intent ||
          !(await accept(intent, subject.id, () => {
            void refresh(latest.current.filters);
          }))
        )
          throw new Error("Inbox write refused");
      }}
      onAnswerLater={async (subject, day) => {
        const intent =
          acknowledge &&
          timeZone &&
          days.includes(day) &&
          decisionIntent(subject, acknowledge, {
            by: endOfDay(day, timeZone),
            timeZone,
          });
        if (
          !intent ||
          !(await accept(intent, subject.id, () => {
            void refresh(latest.current.filters);
          }))
        )
          throw new Error("Inbox write refused");
      }}
      takenBack={activeReversal?.row}
      decisions={
        focusedRequest && decisionPolicy
          ? { [focusedRequest.row.id]: decisionPolicy }
          : empty
      }
      shortcutsEnabled={frame.singleKeyShortcuts}
      initiallyOpen={Boolean((addressed && selection) || rechecking)}
      initiallyResolved={waitingRows.length === 0 && resolved.length > 0}
      older={older}
      onTabChange={(tab) => {
        changeFilters({
          tab,
          order: "default",
          space: query.space,
          agent: query.agent,
        });
      }}
      onFiltersChange={(value: FilterSelections) => {
        changeFilters({
          ...query,
          space: value.space?.at(-1),
          kind: value.kind?.at(-1),
          agent: value.agent?.at(-1),
          unread: Boolean(value.unread?.length),
        });
      }}
      onOrderChange={(order) => {
        changeFilters({ ...query, order });
      }}
      onSelect={(next) => {
        const source = rows.find((item) => itemId(item) === next.id);
        if (!source) return;
        setRechecking(undefined);
        setRecheckError(undefined);
        if ("row" in source && hasMemoryDraft(inboxOwner, next.id)) {
          writeMemoryInboxSelection(scope.viewer, scope.namespaceId, {
            id: next.id,
            space: source.row.space ? { id: source.row.space.id } : null,
            section: next.section,
            addressed: lastAddress.current,
          });
        } else {
          writeMemoryInboxSelection(scope.viewer, scope.namespaceId, undefined);
        }
        select({ position: next, source });
        // A record that closed with a message may be picked again.
        if (selectedId !== next.id || receipt?.closed) setReceipt(undefined);
        if (selectedId !== next.id) {
          focusSequence.current++;
          setFocus(undefined);
          setFocusError(undefined);
        }
      }}
      onDecision={decide}
      onUndo={undo}
      onWithdrawChange={takeBack}
      onTakeBack={async (subject, binding) => {
        await reversal(subject, binding, false);
      }}
      onUndoTakeBack={async (subject, binding) => {
        await reversal(subject, binding, true);
      }}
      onLeaveOutcome={() => {
        setReceipt(undefined);
      }}
      onReadChange={mark}
      onMarkAllRead={mark}
      onLoadOlder={loadOlder}
      newWorkOlder={
        windowState.matches && (current.newWorkCursor || newOlder === "done")
          ? newOlder
          : undefined
      }
      onLoadNewWork={loadNewWork}
      alsoDecideOlder={
        windowState.matches &&
        (current.alsoDecideHasMore ||
          current.alsoDecideCursor ||
          alsoOlder === "done")
          ? alsoOlder
          : undefined
      }
      onLoadAlsoDecide={() => {
        void loadAlsoDecide();
      }}
      onRetry={() => {
        if (
          readError ||
          !windowState.matches ||
          data.waiting ||
          data.items.length
        )
          restart();
        else refreshPage();
      }}
    />
  );
  return view;
}
