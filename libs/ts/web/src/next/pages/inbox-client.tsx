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
  InboxRequestActions,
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
import { answerResult, useHeldNotes } from "./request-held";
import { networkResult } from "./network-result";
import { refreshErrorCodes } from "./request-decision";
import { watchReadReturn } from "./use-fresh-read";

const phoneMedia = "(width <= 760px)";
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

type SelectedRecord = { position: InboxSelection; source: InboxItem };
type FocusState = {
  source: InboxItem;
  detail: InboxDetail;
  receivedAt: number;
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

type HoldClock = { deadline: string; until: number };

function deadlineOf(
  hold: { deadline: string; server_time: string },
  receivedAt = Date.now(),
) {
  return (
    receivedAt +
    Math.max(0, Date.parse(hold.deadline) - Date.parse(hold.server_time))
  );
}

function requestRowsOf(source: {
  waiting: {
    items: readonly InboxRequest[];
    also_decide?: readonly InboxRequest[];
    resolved?: readonly InboxRequest[];
  } | null;
  items: readonly InboxItem[];
  alsoDecide?: readonly InboxRequest[];
}): InboxRequest[] {
  return [
    ...(source.waiting?.items ?? []),
    ...(source.waiting?.also_decide ?? []),
    ...(source.waiting?.resolved ?? []),
    ...(source.alsoDecide ?? []),
    ...source.items.flatMap((item) => ("row" in item ? [item.row] : [])),
  ];
}

function updatesOf(source: { items: readonly InboxItem[] }) {
  return source.items.flatMap((item) =>
    "update" in item ? [item.update] : [],
  );
}

function recordHoldClocks(
  base: Readonly<Record<string, HoldClock>>,
  rows: readonly InboxRequest[],
  receivedAt: number,
  replace = false,
  updates: readonly Extract<InboxItem, { update: unknown }>["update"][] = [],
): Readonly<Record<string, HoldClock>> {
  const next = new Map<string, HoldClock>(
    replace ? undefined : Object.entries(base),
  );
  let changed = false;
  function record(
    id: string,
    hold: { deadline: string; server_time: string } | undefined,
  ) {
    if (hold) {
      const prior = Object.hasOwn(base, id) ? base[id] : undefined;
      if (prior?.deadline === hold.deadline) {
        next.set(id, prior);
      } else {
        next.set(id, {
          deadline: hold.deadline,
          until: deadlineOf(hold, receivedAt),
        });
        changed = true;
      }
    } else if (!replace && next.delete(id)) {
      changed = true;
    }
  }
  for (const row of rows) {
    const notMe = row.resolution?.not_me;
    record(
      row.id,
      row.state === "open" &&
        row.hold?.kind === "pick" &&
        row.hold.state === "held"
        ? row.hold
        : notMe?.operation === "not_me_request" && notMe.state === "held"
          ? notMe.hold
          : undefined,
    );
  }
  for (const update of updates) {
    const notMe = update.not_me;
    record(
      update.id,
      notMe?.operation === "not_me_request" && notMe.state === "held"
        ? notMe.hold
        : undefined,
    );
  }
  if (replace && next.size !== Object.keys(base).length) changed = true;
  return changed ? Object.fromEntries(next) : base;
}

type ReversalEntry = {
  row: string;
  target: Extract<NotMe, { state: "held" }>;
  deadline: string;
  until: number;
  space: { id: string; slug: string } | null;
  focus?: InboxFocus;
  acceptedAt?: number;
  acceptedAtMs?: number;
};

function isSupersededPick(
  row: InboxRequest | undefined,
  deadline: string | undefined,
) {
  if (!row) return false;
  if (row.state !== "open") return true;
  if (row.hold?.kind !== "pick") return false;
  if (row.hold.state === "beaten" || row.hold.state === "settled") return true;
  return (
    row.hold.state === "taken_back" &&
    (!deadline || Date.parse(row.hold.deadline) >= Date.parse(deadline))
  );
}

type Accepted = {
  intent: InboxIntent;
  key: string;
  row: string;
  respond: (receipt: InboxReceipt) => void;
  execute?: () => Promise<InboxSubmission>;
  pending: boolean;
  /** An answer sent while online whose reply never came. */
  lost?: boolean;
};

/** An Undo of a held answer or of a held Not me. */
function isUndo(intent: InboxIntent) {
  return intent.kind === "decision"
    ? intent.undo === true
    : intent.kind === "not-me" && intent.phase === "undo";
}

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
  const [selection, select] = useState(() =>
    addressedRecord(data, filters.tab, addressed, linked),
  );
  const [focus, setFocus] = useState<FocusState>();
  const [focusError, setFocusError] = useState<{
    source: InboxItem;
    detail: ClientText;
    missing?: boolean;
  }>();
  const [focusAttempt, setFocusAttempt] = useState(0);
  const [holdClocks, setHoldClocks] = useState<
    Readonly<Record<string, HoldClock>>
  >(() =>
    recordHoldClocks(
      {},
      requestRowsOf(data),
      Date.now(),
      true,
      updatesOf(data),
    ),
  );
  const [expiredPicks, setExpiredPicks] = useState<
    Readonly<Record<string, string>>
  >({});
  const [takenBackRows, setTakenBackRows] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const heldNotes = useHeldNotes();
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
  const acceptedWrites = useRef(new Set<Accepted>());
  const [preview, setPreview] = useState<Preview>();
  const [goalConsent, setGoalConsent] = useState<GoalConsent>();
  const [sendingPreview, setSendingPreview] = useState(false);
  const [receipt, setReceipt] = useState<ClientReceipt>();
  const [localDecision, setLocalDecision] = useState<
    Record<string, InboxDecisionResult & { deadline?: string }>
  >({});
  const [expiredReversals, setExpiredReversals] = useState<
    Readonly<Record<string, { target: NotMe; deadline: string }>>
  >({});
  const [reversalHolds, setReversalHolds] = useState<
    Readonly<Record<string, ReversalEntry>>
  >({});
  const [undoneReversals, setUndoneReversals] = useState<
    readonly { target: NotMe; deadline: string; acceptedAt: number }[]
  >([]);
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
    (windowState.matches
      ? query.tab === "waiting"
        ? rows.find((item) => "row" in item && item.row.state === "open")
        : rows[0]
      : undefined);
  const selectedId = selected ? itemId(selected) : undefined;
  const selectedSpace =
    selected && "row" in selected ? selected.row.space : null;
  const lostSelectedSpace =
    selectedSpace !== null &&
    (!permissions.has("read_content") ||
      (spacesComplete &&
        !frame.spaces.some(({ id }) => id === selectedSpace.id)));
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

  function publishWindow(next: typeof windowState) {
    latest.current = next;
    setWindow(next);
  }

  const selectedRef = useRef(selected);
  useLayoutEffect(() => {
    selectedRef.current = selected;
  }, [selected]);

  // A row past the first page is not in the read, which then says nothing about its answer.
  function settleAnswers(rows: readonly InboxRequest[]) {
    const covered = new Set(rows.map(({ id }) => id));
    const unanswered = new Set(
      rows.flatMap((row) =>
        row.state === "open" && row.hold?.state !== "held" ? [row.id] : [],
      ),
    );
    setFailedWrites((previous) =>
      previous.filter(
        ({ accepted }) =>
          !accepted.lost ||
          !covered.has(accepted.row) ||
          unanswered.has(accepted.row),
      ),
    );
    heldNotes.read(
      (id) => !unanswered.has(id),
      (id) => unanswered.has(id),
      (id) => covered.has(id),
    );
  }

  // Only the record's own read reaches such a row; for the others the list read is the later word.
  const settleFocused = useEffectEvent((row: InboxRequest) => {
    const listed = requestRowsOf(latest.current.data).some(
      ({ id }) => id === row.id,
    );
    if (!listed && heldNotes.notes[row.id] === "unknown") settleAnswers([row]);
  });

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
    if (!currentWindow || !selected || lostSelectedSpace) return;
    let active = true;
    const generation = focusSequence.current;
    void networkResult(() => focusInbox(scope, readFocus(selected))).then(
      (result) => {
        if (!active || generation !== focusSequence.current) return;
        if (result.ok) {
          setFocusError(undefined);
          setFocus({
            source: selected,
            detail: result.value,
            receivedAt: Date.now(),
          });
          if (result.value.kind === "request") settleFocused(result.value.row);
          setTakenBackRows((before) => {
            const id = itemId(selected);
            if (!before.has(id)) return before;
            const next = new Set(before);
            next.delete(id);
            return next;
          });
        } else {
          setFocus(undefined);
          const missing =
            result.code.startsWith("not_found.") ||
            result.code === "access.denied";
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
    selected,
    focusAttempt,
    currentWindow,
    current,
    lostSelectedSpace,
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

  function readAnswers(
    read: Parameters<typeof requestRowsOf>[0],
    generation?: number,
  ) {
    // The open record's own read comes after the list's and says whether Not me still holds.
    const open = selectedRef.current && itemId(selectedRef.current);
    const rows = requestRowsOf(read);
    const rowById = new Map(rows.map((row) => [row.id, row]));
    const updates = updatesOf(read);
    setTakenBackRows((before) => {
      if (!before.size) return before;
      return open && before.has(open) ? new Set([open]) : new Set();
    });
    setLocalDecision((before) =>
      Object.fromEntries(
        Object.entries(before).filter(
          ([id, { held, deadline }]) =>
            held && !isSupersededPick(rowById.get(id), deadline),
        ),
      ),
    );
    const byId = new Map<string, NotMe | null | undefined>();
    for (const row of rows) byId.set(row.id, row.resolution?.not_me);
    for (const update of updates) byId.set(update.id, update.not_me);
    setReversalHolds((before) => {
      const entries = Object.entries(before);
      if (!entries.length) return before;
      const kept = entries.filter(([id, entry]) => {
        if (!byId.has(id)) return true;
        const shown = byId.get(id);
        if (
          generation !== undefined &&
          entry.acceptedAt !== undefined &&
          generation > entry.acceptedAt &&
          shown?.state !== "held"
        )
          return false;
        if (!shown) return true;
        return (
          shown.state !== "voided" &&
          sameReversal(entry.target, shown) &&
          (shown.state !== "held" || shown.hold.deadline === entry.deadline)
        );
      });
      return kept.length === entries.length ? before : Object.fromEntries(kept);
    });
    if (generation !== undefined) {
      const stillHeld = [...byId.values()].filter(
        (shown): shown is Extract<NotMe, { state: "held" }> =>
          shown?.state === "held",
      );
      setUndoneReversals((before) => {
        if (!before.length) return before;
        const kept = before.filter(
          (u) =>
            generation <= u.acceptedAt ||
            stillHeld.some(
              (shown) =>
                shown.hold.deadline === u.deadline &&
                sameReversal(shown, u.target),
            ),
        );
        return kept.length === before.length ? before : kept;
      });
    }
    settleAnswers(rows);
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
    setHoldClocks((before) =>
      recordHoldClocks(
        before,
        requestRowsOf(result.value),
        Date.now(),
        true,
        updatesOf(result.value),
      ),
    );
    readAnswers(result.value, generation);
    publishWindow({ origin, data: result.value, filters: next, matches: true });
    setReadOverrides({});
    setOlder(result.value.cursor ? "idle" : "done");
    setNewOlder("idle");
    setAlsoOlder("idle");
  }

  const replaceOrigin = useEffectEvent(() => {
    if (latest.current.origin === data) return;
    const generation = ++sequence.current;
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
      select(addressedRecord(data, wanted.tab, addressed, linked));
    }
    // The page an action sends back may predate a lost reply; only a new read settles one.
    const unknown = Object.values(heldNotes.notes).includes("unknown");
    if (wanted.agent || wanted.unread || unknown) {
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
    setHoldClocks((before) =>
      recordHoldClocks(
        before,
        requestRowsOf(data),
        Date.now(),
        true,
        updatesOf(data),
      ),
    );
    readAnswers(data, generation);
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
  const rowRequests = useMemo(() => {
    const byId = new Map<string, InboxRequest>();
    for (const raw of waiting?.items ?? []) byId.set(raw.id, raw);
    for (const raw of waiting?.also_decide ?? []) byId.set(raw.id, raw);
    for (const raw of waiting?.resolved ?? []) byId.set(raw.id, raw);
    for (const item of allRows)
      if ("row" in item) byId.set(item.row.id, item.row);
    if (focusedRequest) byId.set(focusedRequest.row.id, focusedRequest.row);
    return [...byId.values()];
  }, [allRows, focusedRequest, waiting]);
  const [expiredHoldAt, setExpiredHoldAt] = useState(0);
  const clockRow = focusedRequest?.row.id;
  const heldEntries = new Map<
    string,
    {
      outcome: Outcome;
      until: number;
      undo: InboxDecisionBinding;
      deadline?: string;
    }
  >();
  const lapsed = new Map<string, Outcome>();
  for (const row of rowRequests) {
    if (row.state !== "open") continue;
    const isFocused = focusedRequest?.row.id === row.id;
    const local = localDecision[row.id];
    const serverHold =
      row.hold?.kind === "pick" && row.hold.state === "held"
        ? row.hold
        : undefined;
    if (row.hold && !serverHold) continue;
    if (!serverHold && !local?.held) continue;
    const counted = serverHold && expiredPicks[row.id] === serverHold.deadline;
    const holdClock = Object.hasOwn(holdClocks, row.id)
      ? holdClocks[row.id]
      : undefined;
    const until =
      local?.held?.until ??
      (serverHold
        ? holdClock?.deadline === serverHold.deadline
          ? holdClock.until
          : isFocused && focus
            ? deadlineOf(serverHold, focus.receivedAt)
            : undefined
        : undefined);
    if (counted || (until !== undefined && until <= expiredHoldAt)) {
      // A read can still show the hold after its count; the answer stands.
      if (serverHold)
        lapsed.set(row.id, {
          verb: "Answered",
          answer: serverHold.option.label,
        });
      continue;
    }
    if (until === undefined) continue;
    const binding = (isFocused ? decisionPolicy : decisionActions(row))?.inline
      ?.Answered;
    if (!binding) continue;
    const outcome: Outcome | undefined = serverHold
      ? { verb: "Answered", answer: serverHold.option.label }
      : local?.outcome;
    if (!outcome) continue;
    heldEntries.set(row.id, {
      outcome,
      until,
      undo: binding,
      deadline: serverHold?.deadline,
    });
  }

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
    // Offline, the loaded record stays on screen.
    if (navigator.onLine) rerunFocus();
    void refresh(latest.current.filters);
  });

  const rowById = new Map(rowRequests.map((row) => [row.id, row]));
  const expireHolds = useEffectEvent((now: number) => {
    const expired = [...heldEntries.entries()].filter(
      ([, entry]) => entry.until <= now,
    );
    const expiredNotMe = [...activeReversals.entries()].filter(
      ([, entry]) => entry.until <= now,
    );
    // The count's end records the answer, so it stands until a read says otherwise.
    const recorded = [
      ...Object.entries(localDecision).filter(
        ([id, { held, deadline }]) =>
          held &&
          held.until <= now &&
          !isSupersededPick(rowById.get(id), deadline),
      ),
      ...expired,
    ].map(([id, { outcome }]) => [id, { outcome }] as const);
    const expiredIds = new Set([
      ...recorded.map(([id]) => id),
      ...expiredNotMe.map(([id]) => id),
    ]);
    setExpiredHoldAt(now);
    const deadlines = expired.flatMap(([id, entry]) =>
      entry.deadline ? ([[id, entry.deadline]] as const) : [],
    );
    if (deadlines.length)
      setExpiredPicks((before) => ({
        ...before,
        ...Object.fromEntries(deadlines),
      }));
    if (expiredNotMe.length) {
      setExpiredReversals((before) => ({
        ...before,
        ...Object.fromEntries(
          expiredNotMe.map(([id, entry]) => [
            id,
            { target: entry.target, deadline: entry.deadline },
          ]),
        ),
      }));
      setTakenBackRows((before) => {
        const next = new Set(before);
        for (const [id] of expiredNotMe) next.add(id);
        return next;
      });
      setReversalHolds((before) => {
        const entries = Object.entries(before);
        const kept = entries.filter(
          ([id, entry]) =>
            !expiredNotMe.some(
              ([expiredId, expiredEntry]) =>
                expiredId === id &&
                expiredEntry.deadline === entry.deadline &&
                sameReversal(expiredEntry.target, entry.target),
            ),
        );
        return kept.length === entries.length
          ? before
          : Object.fromEntries(kept);
      });
    }
    setLocalDecision((before) => ({
      ...before,
      ...Object.fromEntries(recorded),
    }));
    if (!expiredIds.size || !latest.current.matches) return;
    if (clockRow && expiredIds.has(clockRow)) refreshAtDeadline();
    else void refresh(latest.current.filters);
  });

  const canReadSpace = (space: { id: string; slug: string } | null) =>
    space === null ||
    (permissions.has("read_content") &&
      (!spacesComplete || frame.spaces.some(({ id }) => id === space.id)));
  const allReversals = new Map<string, ReversalEntry>();
  function putReversal(entry: ReversalEntry) {
    if (!canReadSpace(entry.space)) return;
    if (
      undoneReversals.some(
        (u) =>
          u.deadline === entry.deadline && sameReversal(u.target, entry.target),
      )
    )
      return;
    const freshDetail =
      detail?.kind === "update" && detail.update.id === entry.row
        ? detail.update.not_me
        : detail?.kind === "request" && detail.row.id === entry.row
          ? detail.row.resolution?.not_me
          : undefined;
    if (
      freshDetail !== undefined &&
      focus !== undefined &&
      (entry.acceptedAtMs === undefined ||
        focus.receivedAt > entry.acceptedAtMs) &&
      !(
        freshDetail?.state === "held" &&
        sameReversal(freshDetail, entry.target) &&
        freshDetail.hold.deadline === entry.deadline
      )
    )
      return;
    const prior = allReversals.get(entry.row);
    allReversals.set(
      entry.row,
      prior && sameReversal(prior.target, entry.target)
        ? { ...entry, until: Math.min(prior.until, entry.until) }
        : entry,
    );
  }
  function clockUntil(
    id: string,
    hold: { deadline: string; server_time: string },
    isFocused: boolean,
  ) {
    const clock = Object.hasOwn(holdClocks, id) ? holdClocks[id] : undefined;
    return clock?.deadline === hold.deadline
      ? clock.until
      : isFocused && focus
        ? deadlineOf(hold, focus.receivedAt)
        : undefined;
  }
  for (const row of rowRequests) {
    const target = row.resolution?.not_me;
    if (target?.operation !== "not_me_request" || target.state !== "held")
      continue;
    const until = clockUntil(
      row.id,
      target.hold,
      focusedRequest?.row.id === row.id,
    );
    if (until !== undefined)
      putReversal({
        row: row.id,
        target,
        deadline: target.hold.deadline,
        until,
        space: row.space,
        focus: readFocus({ row }),
      });
  }
  for (const item of allRows) {
    if (!("update" in item)) continue;
    const { update } = item;
    const target = update.not_me;
    if (target?.operation !== "not_me_request" || target.state !== "held")
      continue;
    const until = clockUntil(
      update.id,
      target.hold,
      detail?.kind === "update" && detail.update.id === update.id,
    );
    if (until !== undefined)
      putReversal({
        row: update.id,
        target,
        deadline: target.hold.deadline,
        until,
        space: update.space,
        focus: readFocus(item),
      });
  }
  for (const entry of Object.values(reversalHolds)) putReversal(entry);
  const focusedUpdate = detail?.kind === "update" ? detail : undefined;
  if (
    selectedId &&
    focusedUpdate?.update.not_me?.operation === "not_me_request" &&
    focusedUpdate.update.not_me.state === "held" &&
    selected
  ) {
    const target = focusedUpdate.update.not_me;
    putReversal({
      row: selectedId,
      target,
      deadline: target.hold.deadline,
      until: deadlineOf(target.hold, focus?.receivedAt),
      space: focusedUpdate.update.space,
      focus: readFocus(selected),
    });
  }
  const activeReversals = new Map<string, ReversalEntry>();
  const lapsedReversals = new Map<string, ReversalEntry>();
  for (const [id, entry] of allReversals) {
    const expired = Object.hasOwn(expiredReversals, id)
      ? expiredReversals[id]
      : undefined;
    if (
      entry.until <= expiredHoldAt ||
      (expired &&
        expired.deadline === entry.deadline &&
        sameReversal(expired.target, entry.target))
    )
      lapsedReversals.set(id, entry);
    else activeReversals.set(id, entry);
  }
  const holdDeadlines = [
    ...[...heldEntries.values()].map(({ until }) => until),
    ...Object.entries(localDecision).flatMap(([id, { held, deadline }]) =>
      held && !isSupersededPick(rowById.get(id), deadline) ? [held.until] : [],
    ),
    ...[...activeReversals.values()].map(({ until }) => until),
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
        expireHolds(Math.max(Date.now(), nextHoldUntil));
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
    setHoldClocks((before) =>
      recordHoldClocks(
        before,
        requestRowsOf(result.value),
        Date.now(),
        false,
        updatesOf(result.value),
      ),
    );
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
      const deliver = async (): Promise<InboxSubmission> => {
        if (!accepted.execute) {
          const prepared = await prepare(intent, key);
          if (!prepared.ok) return prepared;
          if ("kind" in prepared.value)
            return { ok: true, value: prepared.value };
          accepted.execute = prepared.value.execute;
        }
        return accepted.execute();
      };
      let response: InboxSubmission | undefined;
      if (isUndo(intent)) {
        const notMe = intent.kind === "not-me";
        // A new hold can be ahead of its row, which still shows the one taken back.
        const until = notMe
          ? activeReversals.get(row)?.until
          : (localDecision[row]?.held?.until ?? heldEntries.get(row)?.until);
        const late = notMe ? "lateNotMe" : "late";
        response = await heldNotes.undo(row, until ?? 0, deliver, late);
      } else {
        const sent = await answerResult(deliver);
        response = sent.result;
        // A drop while still preparing never sent the answer.
        accepted.lost =
          sent.lost &&
          accepted.execute !== undefined &&
          intent.kind === "decision" &&
          intent.operation === "answer_request";
        if (accepted.lost) {
          heldNotes.note(row, "unknown");
          void refresh(latest.current.filters);
        }
      }
      if (!response) {
        // The card's note says it, and nothing is left to send.
        acceptedWrites.current.delete(accepted);
        return true;
      }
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
    const focusedMatches = focusedRequest?.row.id === subject.id;
    const row = focusedMatches
      ? focusedRequest.row
      : undo
        ? (rowRequests.find((candidate) => candidate.id === subject.id) ??
          (selected && "row" in selected ? selected.row : undefined))
        : focusedRequest?.row;
    if (
      !row ||
      (focusedMatches && !focusedRequest.canDecide) ||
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
          deadline: hold.deadline,
        };
        applied = held;
        setLocalDecision((before) => ({ ...before, [subject.id]: held }));
      } else {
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
          ) {
            setReversalHolds((before) => ({
              ...before,
              [row]: {
                row,
                target: {
                  ...target,
                  mode: "hold",
                  state: "held",
                  hold: { ...hold, state: "held" },
                },
                deadline: hold.deadline,
                until: deadlineOf(hold),
                space,
                focus: source,
                acceptedAt: sequence.current,
                acceptedAtMs: Date.now(),
              },
            }));
          } else {
            const doneDeadline =
              target.state === "held" ? target.hold.deadline : undefined;
            if (doneDeadline !== undefined) {
              const acceptedAt = sequence.current;
              setUndoneReversals((before) => [
                ...before.filter(
                  (u) =>
                    !(
                      u.deadline === doneDeadline &&
                      sameReversal(u.target, target)
                    ),
                ),
                { target, deadline: doneDeadline, acceptedAt },
              ]);
            }
            setReversalHolds((before) => {
              const entries = Object.entries(before);
              const kept = entries.filter(
                ([id, entry]) =>
                  id !== row &&
                  !(
                    doneDeadline !== undefined &&
                    sameReversal(entry.target, target) &&
                    entry.deadline === doneDeadline
                  ),
              );
              return kept.length === entries.length
                ? before
                : Object.fromEntries(kept);
            });
          }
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
    const listed = undo ? activeReversals.get(subject.id) : undefined;
    if (
      listed?.focus &&
      (!selected || itemId(selected) !== subject.id || !detail)
    ) {
      if (!scoped(subject, listed.row, listed.space?.id)) return;
      const exact = reversalBinding(listed.target);
      if (
        exact.operation !== binding.operation ||
        exact.version !== binding.version ||
        exact.targetId !== binding.targetId
      )
        return;
      return reverse(
        {
          source: listed.focus,
          target: listed.target,
          space: listed.space ?? null,
          row: subject.id,
        },
        "undo",
      );
    }
    const space =
      detail?.kind === "request" ? detail.row.space : detail?.update.space;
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
    const active = activeReversals.get(subject.id);
    const lapsed = lapsedReversals.get(subject.id);
    const target = active ? active.target : currentTarget;
    if (
      !target ||
      target.state !== (undo ? "held" : "available") ||
      (undo && lapsed && sameReversal(lapsed.target, target))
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
  for (const [id, entry] of heldEntries) {
    outcomes[id] = entry.outcome;
    heldPicks[id] = { until: entry.until };
  }
  const decisions: Record<string, InboxRequestActions> = {};
  for (const [id, entry] of heldEntries)
    decisions[id] = { inline: {}, changes: {}, undo: entry.undo };
  const recordedRows = new Set<string>();
  for (const [id, { outcome, held }] of Object.entries(localDecision))
    if (!held) {
      recordedRows.add(id);
      outcomes[id] = outcome;
    }
  for (const [id, outcome] of lapsed) {
    recordedRows.add(id);
    outcomes[id] = outcome;
  }
  if (focusedRequest && decisionPolicy) {
    const held = heldEntries.get(focusedRequest.row.id);
    decisions[focusedRequest.row.id] = held
      ? { ...decisionPolicy, undo: held.undo }
      : decisionPolicy;
  }
  for (const id of recordedRows) decisions[id] = { inline: {}, changes: {} };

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
    const canReverse = show
      ? canReverseUpdate(show)
      : activeReversals.has(update.id);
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
      show?.update.not_me ?? update.not_me,
      canReverse,
    );
  }
  function withReversal(
    act: ReturnType<typeof requestRowActivity>,
    shown: NotMe | null | undefined,
    canReverse: boolean,
  ) {
    const active = activeReversals.get(act.id);
    const lapsed = lapsedReversals.get(act.id);
    const prior = Object.hasOwn(expiredReversals, act.id)
      ? expiredReversals[act.id]
      : undefined;
    const expired =
      prior &&
      shown?.state === "held" &&
      shown.hold.deadline === prior.deadline &&
      sameReversal(shown, prior.target);
    if (active || lapsed || expired) {
      act.outcomeState = undefined;
      act.state = t("web.catchUp.inbox.takenBack");
      act.receipt = {
        ...(act.receipt ?? { verb: "", text: "", channel: "" }),
        takeBack: undefined,
        undoTakeBack:
          active && canReverse ? reversalBinding(active.target) : undefined,
      };
    }
    return act;
  }
  function showRequest(row: InboxRequest) {
    const actual = actualRow(row);
    const canReverse =
      focusedRequest?.row.id === row.id
        ? focusedRequest.canDecide
        : activeReversals.has(row.id);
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
    (selectedId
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
  const editorRow =
    focusedRow ?? (selected && "row" in selected ? selected.row : undefined);
  const editor = editorRow?.state === "open" &&
    windowState.matches &&
    !lostSelectedSpace &&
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
    // No retry until a read says whether the answer arrived.
    .filter(({ accepted }) => heldNotes.notes[accepted.row] !== "unknown")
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
      recentOutcomes={recordedRows}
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
      heldNotes={Object.fromEntries(
        Object.keys(heldNotes.notes).map((id) => [id, heldNotes.outcome(id)]),
      )}
      lostReplies={heldNotes.lost}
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
      takenBack={
        new Set([
          ...takenBackRows,
          ...activeReversals.keys(),
          ...lapsedReversals.keys(),
        ])
      }
      decisions={decisions}
      shortcutsEnabled={frame.singleKeyShortcuts}
      initiallyOpen={Boolean(addressed && selection)}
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
