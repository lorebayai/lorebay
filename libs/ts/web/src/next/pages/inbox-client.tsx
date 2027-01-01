"use client";

import type { ProposalNotMeControl } from "../../api/proposal-decision";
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
import { z } from "zod";

import type { GoalConfirmation } from "../../api/goal-confirmation";
import type { InboxAgent } from "../../api/notifications";
import { LostAccessBanner } from "../../shell/lost-access-banner";
import { leaveBackStep } from "../../shell/back-step";
import {
  inboxKnowledgeProposals,
  requiresInboxHandoff,
  type InboxOperation,
  type InboxRequest,
  type NotMe,
  type RelayedDecisionItem,
} from "../../api/requests";
import { matchRoute, routePath } from "../../routes";
import { isAgentJoinRequest } from "../../tables/request-name";
import type { FrameData } from "../../server/frame";
import {
  connectionMissingKey,
  noAnswerKey,
  newIdempotencyKey,
  refusalText,
  signInUnreachableKey,
} from "../../shell/action-result";
import {
  dropResume,
  freshSignInUrl,
  pruneResumes,
  readResume,
  saveResume,
  stripResumeParam,
} from "../../shell/resume";
import {
  isInboxApprovalResume,
  type InboxApprovalResume,
} from "./inbox-approval-resume";
import type { WebMessageKey } from "../../../messages";
import type { NotificationGroup } from "../../slots";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import { usePageRoutes } from "../../shell/page-routes";
import {
  basedRouteHref,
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
  type ClosedQuestion,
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
  canReverseRelayed,
  canReverseUpdate,
  decisionActions,
  exactDecision,
  inboxFilterChoices,
  filterSelections,
  operationVerb,
  questionReceiptTrail,
  readFocus,
  relayedDecisionActivity,
  requestRowActivity,
  requestView,
  resolutionOutcome,
  reversalBinding,
  updateActivity,
  verbForRequest,
  withSettledProposals,
  type SettledProposals,
} from "./inbox-projection";
import {
  entryTakeBackDecisionId,
  reversalOutcomeId,
  useDecisionOutcomes,
} from "./request-held";
import { handOffHistoryEntry, movedReasonForRequest } from "./request-move";
import { networkResult } from "./network-result";
import {
  closedCardFor,
  closedQuestionReason,
  refreshErrorCodes,
} from "./request-decision";
import { watchReadReturn } from "./use-fresh-read";

const phoneMedia = "(width <= 760px)";
const empty = {};
type Older = "idle" | "loading" | "error" | "done";
type ClientText =
  | {
      kind: "refusal";
      messageKey?: Parameters<Translate>[0];
      detail?: string;
      fieldErrors?: readonly { field: string; detail: string }[];
      fallback: WebMessageKey;
      brand?: boolean;
      short?: WebMessageKey;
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
      text.messageKey === connectionMissingKey ||
      text.messageKey === noAnswerKey;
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

type ClientProblem = ClientText & { intent?: InboxIntent["kind"] };
type ClientReceipt = Omit<InboxWriteReceipt, "message"> & {
  message: ClientProblem;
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
  if ("row" in item) return item.row.id;
  if ("update" in item) return item.update.id;
  return item.relayed.id;
}

function windowItems(data: InboxData, tab: InboxFilters["tab"]): InboxItem[] {
  return tab === "all"
    ? data.items
    : [
        ...(data.waiting?.items ?? []).toSorted(
          (left, right) => Number(right.blocking) - Number(left.blocking),
        ),
        ...(data.waiting?.also_decide ?? []),
        ...(data.waiting?.resolved ?? []),
      ]
        .map((row): InboxItem => ({ row }))
        .concat(
          (data.relayed?.items ?? []).map((relayed): InboxItem => ({
            relayed,
          })),
        );
}

function addressedRecord(
  data: InboxData,
  tab: InboxFilters["tab"],
  address?: string,
  linked?: InboxRequest,
  linkedRelayed?: RelayedDecisionItem,
): SelectedRecord | undefined {
  if (!address) return;
  const source =
    windowItems(data, tab).find((item) =>
      "row" in item
        ? item.row.id === address || item.row.key === address
        : "relayed" in item && item.relayed.id === address,
    ) ??
    (linked?.id === address ? { row: linked } : undefined) ??
    (linkedRelayed?.id === address ? { relayed: linkedRelayed } : undefined);
  if (source)
    return {
      source,
      position: {
        id: itemId(source),
        section:
          tab === "all"
            ? "all"
            : "relayed" in source ||
                ("row" in source && source.row.state !== "open")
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

function appendRelayed(base: InboxData, page: InboxPageData): InboxData {
  const existing = base.relayed?.items ?? [];
  const ids = new Set(existing.map(({ id }) => id));
  const incoming = page.relayed;
  if (!incoming) return base;
  return {
    ...base,
    readAt: page.readAt,
    relayedCursor: page.relayedCursor,
    relayed: {
      ...incoming,
      items: [...existing, ...incoming.items.filter(({ id }) => !ids.has(id))],
    },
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

type HoldRecord = {
  id?: string;
  state: "held" | "expired";
  requestId: string;
  deadline: string;
  until: number;
  outcome?: Outcome;
  undo?: InboxDecisionBinding;
  target?: Extract<NotMe, { state: "held" }>;
  space: { id: string; slug: string } | null;
  focus?: InboxFocus;
  acceptedAt?: number;
};
type HoldMap = Readonly<Record<string, HoldRecord | { state: "undone" }>>;
const holdKey = (id: string, dl: string) => `${id}\0${dl}`;
const holdOf = (h: HoldMap, id: string, dl: string) =>
  Object.hasOwn(h, holdKey(id, dl)) ? h[holdKey(id, dl)] : undefined;
const heldNotMe = (v: NotMe | null | undefined) =>
  v?.operation === "not_me_request" && v.state === "held" ? v : undefined;
function isPickEnded(row: InboxRequest | undefined, record: HoldRecord) {
  if (!row) return false;
  if (row.state !== "open") return true;
  const hold = row.hold;
  if (hold?.kind !== "pick") return false;
  if (hold.state === "settled" || hold.state === "beaten") return true;
  const order = Date.parse(hold.deadline) - Date.parse(record.deadline);
  return hold.state === "taken_back"
    ? hold.id === record.id || order >= 0
    : hold.id !== record.id && order > 0;
}
const nmHold = (
  v: NotMe | null | undefined,
  space: HoldRecord["space"],
  focus: InboxFocus | undefined,
  at: number,
): HoldRecord | undefined => {
  const nm = heldNotMe(v);
  return (
    nm && {
      id: nm.hold.id,
      state: "held",
      requestId: nm.request.id,
      deadline: nm.hold.deadline,
      until: deadlineOf(nm.hold, at),
      target: nm,
      space,
      focus,
    }
  );
};
const rowHold = (
  r: InboxRequest,
  at: number,
  focus?: InboxFocus,
): HoldRecord | undefined =>
  r.state === "open" && r.hold?.kind === "pick" && r.hold.state === "held"
    ? {
        id: r.hold.id,
        state: "held",
        requestId: r.id,
        deadline: r.hold.deadline,
        until: deadlineOf(r.hold, at),
        outcome: { verb: "Answered", answer: r.hold.option.label },
        undo: decisionActions(r).inline?.Answered,
        space: r.space,
      }
    : r.proposals.length < 2
      ? nmHold(
          r.resolution?.not_me,
          r.space,
          focus ?? readFocus({ row: r }),
          at,
        )
      : undefined;
const detailHold = (
  d: InboxDetail | undefined,
  focus: InboxFocus | undefined,
  at: number,
) =>
  d &&
  (d.kind === "request"
    ? rowHold(d.row, at, focus)
    : d.kind === "relayed"
      ? nmHold(d.item.not_me, d.item.space, focus, at)
      : nmHold(d.update.not_me, d.update.space, focus, at));
function syncHolds(
  base: HoldMap,
  src: Parameters<typeof requestRowsOf>[0] & {
    relayed?: InboxData["relayed"];
  },
  at: number,
  replace: boolean,
  gen?: number,
  keepPicks = false,
): HoldMap {
  const rows = requestRowsOf(src);
  const relayed = src.relayed?.items ?? [];
  const named = new Set<string>();
  const next: Record<string, HoldMap[string]> = replace ? {} : { ...base };
  let changed = false;
  const put = (e: HoldRecord | undefined) => {
    if (!e) return;
    const k = holdKey(e.requestId, e.deadline);
    named.add(k);
    const prior = holdOf(base, e.requestId, e.deadline);
    next[k] = prior ?? e;
    if (!prior) changed = true;
  };
  for (const r of rows) put(rowHold(r, at));
  for (const r of relayed)
    put(nmHold(r.not_me, r.space, readFocus({ relayed: r }), at));
  for (const item of src.items)
    if ("update" in item)
      put(nmHold(item.update.not_me, item.update.space, readFocus(item), at));
  if (replace) {
    const byId = new Map(rows.map((r) => [r.id, r]));
    for (const [k, e] of Object.entries(base)) {
      if (named.has(k)) continue;
      // Once an Undo is forgotten, the record read while the answer was held looks stale.
      const relayedVoided =
        e.state === "held" &&
        e.target !== undefined &&
        relayed.some(
          (r) =>
            r.not_me?.state === "voided" &&
            r.not_me.operation === "not_me_request" &&
            e.target?.operation === "not_me_request" &&
            r.not_me.request.id === e.target.request.id &&
            r.not_me.decision === e.target.decision,
        );
      if (
        e.state === "undone" ||
        (e.state === "held" &&
          e.acceptedAt !== undefined &&
          (gen === undefined ||
            gen <= e.acceptedAt ||
            (keepPicks && !e.target)) &&
          !(e.target
            ? byId.get(e.requestId)?.resolution?.not_me?.state === "voided" ||
              relayedVoided
            : isPickEnded(byId.get(e.requestId), e)))
      )
        next[k] = e;
      else changed = true;
    }
  }
  return changed ? next : base;
}

type Accepted = {
  intent: InboxIntent;
  key: string;
  row: string;
  respond: (receipt: InboxReceipt | undefined) => void;
  execute?: () => Promise<InboxSubmission>;
  pending: boolean;
  askOnly?: boolean;
};

function isDecision(intent: InboxIntent) {
  return (
    intent.kind === "goal-confirm" ||
    (intent.kind === "not-me" && intent.phase !== "preview") ||
    (intent.kind === "decision" &&
      ![
        "hand_off_request",
        "reassign_request",
        "ack_request",
        "ack_goal",
      ].includes(intent.operation))
  );
}

function isRequestDecision(intent: InboxIntent) {
  return (
    intent.kind === "decision" &&
    !intent.undo &&
    (intent.operation === "answer_request" ||
      intent.operation === "approve_request" ||
      intent.operation === "decline_request")
  );
}

function decisionTargets(intent: InboxIntent, row: string) {
  if (intent.kind === "not-me") {
    const target = intent.target;
    if (target.operation === "not_me_request") return [row, target.request.id];
    if (target.operation === "not_me_task")
      return [row, `not-me:${target.task.task_id}`];
    return [row, entryTakeBackDecisionId(target.entry.id)];
  }
  if (intent.kind === "decision" || intent.kind === "goal-confirm")
    return [row, intent.request.id];
  return [row];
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
  if ("relayed" in item) {
    const { id, space, not_me } = item.relayed;
    return [id, space.id, not_me?.state, heldNotMe(not_me)?.hold.deadline];
  }
  if (!("row" in item)) return [item.update.id];
  const { id, state, space, target, hold, decisions, resolution, proposals } =
    item.row;
  // A held or taken-back answer leaves the choices as they were.
  // Dimming them while the record is read again loses a quick press.
  const outcome =
    hold?.state === "held" || hold?.state === "taken_back" ? undefined : hold;
  return [
    id,
    state,
    space?.id,
    target?.version,
    outcome?.state,
    outcome?.deadline,
    decisions.map((decision) => [
      decision.operation,
      decision.bound,
      decision.requires_step_up,
      decision.channel_limit,
      decision.required_parts,
    ]),
    resolution?.version,
    resolution?.not_me?.state,
    inboxKnowledgeProposals
      .safeParse(proposals)
      .data?.map(({ id, status, erased, taken_back_by, relayed }) => {
        const target = relayed?.not_me;
        const hold = heldNotMe(target)?.hold;
        return [
          id,
          status,
          erased?.at,
          taken_back_by,
          target?.state,
          target ? reversalBinding(target) : undefined,
          target?.operation === "not_me_request" ? target.mode : undefined,
          hold?.id,
          hold?.deadline,
        ];
      }),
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
        left.proposalId === right.proposalId &&
        left.held === right.held &&
        sameReversal(left.target, right.target) &&
        samePayload(left.preview, right.preview)
      );
    case "decision":
      return (
        right.kind === left.kind &&
        left.operation === right.operation &&
        left.targetId === right.targetId &&
        Boolean(left.undo) === Boolean(right.undo) &&
        left.deadline === right.deadline &&
        left.held === right.held &&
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
    samePayload(
      { ...next.bound, preview: undefined },
      { ...earlier.bound, preview: undefined },
    )
  );
}

type Preview = {
  source: InboxFocus;
  target: NotMe;
  proposalId?: string;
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
  initialAgent,
  permissions,
  webBase,
  addressed,
  notMe,
  linkedRelayed,
  linked,
  linkedClosed,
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
  initialAgent?: InboxAgent;
  permissions: ReadonlySet<string>;
  webBase: string;
  addressed?: string;
  /** The relayed answer the address asks to take back, as its email's Not me does. */
  notMe?: string;
  linkedRelayed?: RelayedDecisionItem;
  linked?: InboxRequest;
  linkedClosed?: "stale" | "withdrawn";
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
    addressedRecord(
      data,
      filters.tab,
      addressed ?? notMe,
      linked,
      linkedRelayed,
    ),
  );
  const [leftClosedAddress, setLeftClosedAddress] = useState<string>();
  const [focus, setFocus] = useState<FocusState>();
  const [closedCard, setClosedCard] = useState<
    ClosedQuestion & { id: string }
  >();
  const answeredHere = useRef(new Set<string>());
  // One batch sends every decision through the render it was pressed in, so state can't tell.
  const settledProposalIds = useRef(new Set<string>());
  const [focusError, setFocusError] = useState<{
    source: InboxItem;
    detail: ClientText;
    missing?: boolean;
  }>();
  const [focusAttempt, setFocusAttempt] = useState(0);
  const [holds, setHolds] = useState<HoldMap>(() =>
    syncHolds({}, data, Date.now(), true),
  );
  const [listReadAt, setListReadAt] = useState(() => Date.now());
  const heldNotes = useDecisionOutcomes(scope.namespaceId);
  const [errorRows, setErrors] = useState<
    Readonly<Record<string, ClientProblem>>
  >({});
  const [readError, setReadError] = useState<ClientText>();
  const [loading, setLoading] = useState(false);
  const [older, setOlder] = useState<Older>(data.cursor ? "idle" : "done");
  const [newOlder, setNewOlder] = useState<Older>("idle");
  const [alsoOlder, setAlsoOlder] = useState<Older>("idle");
  const [relayedOlder, setRelayedOlder] = useState<Older>("idle");
  const [failedWrites, setFailedWrites] = useState<
    { accepted: Accepted; detail: ClientText }[]
  >([]);
  const acceptedWrites = useRef(new Set<Accepted>());
  const resumedKey = useRef<string | undefined>(undefined);
  const [preview, setPreview] = useState<Preview>();
  const [goalConsent, setGoalConsent] = useState<GoalConsent>();
  const [sendingPreview, setSendingPreview] = useState(false);
  const [receipt, setReceipt] = useState<ClientReceipt>();
  const [agentChoices, setAgentChoices] = useState(() =>
    initialAgent
      ? new Map<string, InboxAgent>([[initialAgent.id, initialAgent]])
      : new Map<string, InboxAgent>(),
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
  const relayedItems = current.relayed?.items ?? [];
  const allRows = current.items;
  const rows = useMemo(
    () => windowItems(current, query.tab),
    [current, query.tab],
  );
  const currentWindow = windowState.matches && windowState.origin === data;
  const matched = currentWindow
    ? rows.find((item) => itemId(item) === selection?.position.id)
    : undefined;
  const showLinkedNotice =
    linkedClosed !== undefined && leftClosedAddress !== addressed;
  const selected = showLinkedNotice
    ? undefined
    : (matched ??
      selection?.source ??
      (windowState.matches
        ? query.tab === "waiting"
          ? query.resolvedFilter === "relayed"
            ? (rows.find((item) => "relayed" in item) ??
              rows.find((item) => "row" in item && item.row.state === "open"))
            : rows.find((item) => "row" in item && item.row.state === "open")
          : rows[0]
        : undefined));
  const selectedId = selected ? itemId(selected) : undefined;
  const isClosedCard = closedCard !== undefined && closedCard.id === selectedId;
  const selectedSpace = selected
    ? "row" in selected
      ? selected.row.space
      : "relayed" in selected
        ? selected.relayed.space
        : null
    : null;
  const lostSelectedSpace =
    selectedSpace !== null &&
    (!permissions.has("read_content") ||
      (spacesComplete &&
        !frame.spaces.some(({ id }) => id === selectedSpace.id)));
  if (
    lostSelectedSpace &&
    selected &&
    "row" in selected &&
    (selected.row.kind === "question" || selected.row.kind === "approval") &&
    (selected.row.state === "open" || isClosedCard) &&
    (closedCard?.id !== selected.row.id || closedCard.reason !== "no-access")
  ) {
    if (selection?.position.id !== selected.row.id)
      select({
        position: {
          id: selected.row.id,
          section: query.tab === "all" ? "all" : "queue",
        },
        source: selected,
      });
    setClosedCard(closedCardFor(selected.row.id, "no-access"));
    setFailedWrites((previous) =>
      previous.filter((item) => item.accepted.row !== selected.row.id),
    );
  }
  if (
    lostSelectedSpace &&
    ((focus?.detail.kind === "request" && focus.detail.row.id === selectedId) ||
      (focus?.detail.kind === "relayed" && focus.detail.item.id === selectedId))
  )
    setFocus(undefined);
  // The loaded record stays through a reload, so a press isn't lost; the server refuses an old version.
  const cachedDetail =
    windowState.matches &&
    !lostSelectedSpace &&
    focus &&
    selected &&
    samePayload(decidedOn(focus.source), decidedOn(selected))
      ? focus.detail
      : undefined;
  const listHeld = heldNotMe(
    selected
      ? "row" in selected
        ? selected.row.resolution?.not_me
        : "relayed" in selected
          ? selected.relayed.not_me
          : selected.update.not_me
      : undefined,
  );
  const cachedHold = detailHold(cachedDetail, undefined, 0);
  const stale =
    cachedDetail &&
    focus &&
    focus.receivedAt <= listReadAt &&
    ((cachedHold &&
      !holdOf(holds, cachedHold.requestId, cachedHold.deadline)) ||
      (listHeld &&
        (!cachedHold?.target ||
          cachedHold.deadline !== listHeld.hold.deadline)));
  if (stale) {
    setFocus(undefined);
    setFocusAttempt((before) => before + 1);
  }
  const detail = stale ? undefined : cachedDetail;
  const linkedAnswer =
    detail?.kind === "relayed" && detail.item.id === notMe
      ? detail.item
      : undefined;
  const linkedTakeBack =
    linkedAnswer?.not_me?.state === "available"
      ? {
          subject: {
            namespaceId: scope.namespaceId,
            id: linkedAnswer.id,
            spaceId: linkedAnswer.space.id,
          },
          binding: reversalBinding(linkedAnswer.not_me),
          // A held take-back is sent at once, so it waits for a press here.
          held:
            linkedAnswer.not_me.operation === "not_me_request" &&
            linkedAnswer.not_me.mode === "hold",
        }
      : undefined;
  const [closedQuestion, setClosedQuestion] = useState<string>();
  const heldQuestion =
    linkedTakeBack?.held && linkedTakeBack.subject.id !== closedQuestion
      ? linkedTakeBack
      : undefined;
  const previewed = useRef<string>(undefined);
  const previewLinkedTakeBack = useEffectEvent(() => {
    if (!linkedTakeBack || linkedTakeBack.held) return;
    if (previewed.current === linkedTakeBack.subject.id) return;
    previewed.current = linkedTakeBack.subject.id;
    void takeBackFromLink(linkedTakeBack);
  });
  useEffect(() => {
    previewLinkedTakeBack();
  }, [detail]);

  function publishWindow(next: typeof windowState) {
    latest.current = next;
    setWindow(next);
  }

  const selectedRef = useRef(selected);
  useLayoutEffect(() => {
    selectedRef.current = selected;
  }, [selected]);

  function evictRow(id: string, keepSelection = false) {
    const window = latest.current;
    const { items, waiting } = window.data;
    const other = (row: InboxRequest) => row.id !== id;
    publishWindow({
      ...window,
      data: {
        ...window.data,
        items: items.filter((item) => itemId(item) !== id),
        // A record left in a list is selected and read again, without end.
        waiting: waiting && {
          ...waiting,
          items: waiting.items.filter(other),
          also_decide: waiting.also_decide.filter(other),
          resolved: waiting.resolved.filter(other),
        },
      },
    });
    if (!keepSelection)
      select((before) => (before?.position.id === id ? undefined : before));
    if (windowRead.current === "refresh") void refresh(window.filters);
  }
  const evictRecord = useEffectEvent(evictRow);

  function replaceRequestAddress(id?: string) {
    const url = new URL(window.location.href);
    if (id) url.searchParams.set("request", id);
    else url.searchParams.delete("request");
    if (url.href !== window.location.href)
      window.history.replaceState(null, "", url);
  }

  function pinClosed(
    item: InboxItem,
    reason: ClosedQuestion["reason"],
    asker?: string,
  ) {
    const id = itemId(item);
    setFocusError(undefined);
    recordError(id);
    setReceipt((before) => (before?.row === id ? undefined : before));
    select({
      position: {
        id,
        section: latest.current.filters.tab === "all" ? "all" : "queue",
      },
      source: item,
    });
    if (reason !== "no-access") replaceRequestAddress(id);
    setClosedCard(closedCardFor(id, reason, asker));
    if (reason === "no-access") {
      for (const entry of acceptedWrites.current)
        if (entry.row === id) acceptedWrites.current.delete(entry);
      setFailedWrites((previous) =>
        previous.filter((item) => item.accepted.row !== id),
      );
      evictRow(id, true);
    }
  }
  const pinClosedCard = useEffectEvent(pinClosed);

  // A closed request's record can't be read, so it closes and the list says why.
  const closeRequest = useEffectEvent((id: string) => {
    evictRecord(id);
    setReceipt((before) =>
      before?.row === id && before.refused
        ? { ...before, closed: true }
        : {
            row: id,
            message: {
              kind: "key",
              key: "web.catchUp.inbox.requestClosed",
            },
            refused: false,
            closed: true,
          },
    );
  });

  useEffect(() => {
    if (closedCard?.reason !== "no-access") return;
    for (const entry of acceptedWrites.current)
      if (entry.row === closedCard.id) acceptedWrites.current.delete(entry);
    evictRecord(closedCard.id, true);
  }, [closedCard?.id, closedCard?.reason]);

  useEffect(() => {
    if (
      !currentWindow ||
      !selected ||
      lostSelectedSpace ||
      (isClosedCard && closedCard.reason !== "decided")
    )
      return;
    let active = true;
    const generation = focusSequence.current;
    const openedItem =
      selection && selection.position.id === selectedId
        ? selection.source
        : selected;
    const startedOpen =
      "row" in openedItem &&
      (openedItem.row.kind === "question" ||
        openedItem.row.kind === "approval") &&
      openedItem.row.state === "open";
    void networkResult(() => focusInbox(scope, readFocus(selected))).then(
      (result) => {
        if (!active || generation !== focusSequence.current) return;
        if (result.ok) {
          setFocusError(undefined);
          const now = Date.now();
          if (
            !isClosedCard &&
            startedOpen &&
            result.value.kind === "request" &&
            result.value.row.id === itemId(selected)
          ) {
            const rowId = result.value.row.id;
            const pendingOwnAnswer = [...acceptedWrites.current].some(
              (entry) =>
                entry.pending &&
                entry.row === rowId &&
                isRequestDecision(entry.intent),
            );
            if (
              result.value.row.state === "withdrawn" ||
              result.value.row.state === "stale" ||
              (result.value.row.state === "resolved" &&
                !pendingOwnAnswer &&
                !answeredHere.current.has(rowId) &&
                !heldNotes.lost.has(rowId))
            ) {
              pinClosedCard(
                { row: result.value.row },
                result.value.row.state === "resolved"
                  ? "decided"
                  : result.value.row.state,
                result.value.row.asker.name,
              );
              return;
            }
          }
          setFocus({ source: selected, detail: result.value, receivedAt: now });
          const rec = detailHold(result.value, readFocus(selected), now);
          if (rec)
            setHolds((b) =>
              holdOf(b, rec.requestId, rec.deadline)
                ? b
                : { ...b, [holdKey(rec.requestId, rec.deadline)]: rec },
            );
          if (result.value.kind === "request") {
            const { id, hold } = result.value.row;
            if (hold?.kind === "pick" && hold.state === "taken_back")
              setHolds((b) => ({
                ...b,
                [holdKey(id, hold.deadline)]: { state: "undone" },
              }));
          }
        } else {
          if (isClosedCard) return;
          setFocus(undefined);
          const missing =
            result.code.startsWith("not_found.") ||
            result.code === "access.denied";
          if (
            missing &&
            "update" in selected &&
            selected.update.kind === "comment"
          ) {
            evictRecord(selected.update.id);
            return;
          }
          // Other reasons live only in their record, which closing would take with it.
          if (
            "row" in selected &&
            selected.row.decisions.some(
              ({ operation }) => operation === "decline_knowledge",
            ) &&
            (result.code === "request.already_withdrawn" ||
              result.code === "request.already_stale")
          ) {
            closeRequest(selected.row.id);
            return;
          }
          if (
            "row" in selected &&
            (selected.row.kind === "question" ||
              selected.row.kind === "approval")
          ) {
            const reason = closedQuestionReason(result.code);
            if (reason) {
              pinClosedCard(selected, reason, selected.row.asker.name);
              return;
            }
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
    isClosedCard,
    closedCard?.reason,
    heldNotes.lost,
    selection,
    selectedId,
  ]);

  const [agentsFrom, setAgentsFrom] = useState<InboxData>();
  if (agentsFrom !== current) {
    setAgentsFrom(current);
    const next = new Map<string, InboxAgent>();
    function rememberAgent(agent: InboxAgent) {
      next.set(agent.id, agent);
    }
    if (initialAgent && !agentChoices.has(initialAgent.id))
      rememberAgent(initialAgent);
    for (const item of current.items) {
      if ("row" in item && item.row.asker.kind === "agent")
        rememberAgent(item.row.asker);
      if ("update" in item && item.update.agent)
        rememberAgent(item.update.agent);
    }
    for (const row of current.waiting?.items ?? [])
      if (row.asker.kind === "agent") rememberAgent(row.asker);
    for (const item of current.relayed?.items ?? [])
      rememberAgent({
        id: item.relay.agent.id,
        name: item.relay.agent.name,
        sponsor: item.relay.sponsor,
      });
    if (next.size) setAgentChoices(new Map([...agentChoices, ...next]));
  }

  function readAnswers(
    read: Parameters<typeof requestRowsOf>[0] & {
      relayed?: InboxData["relayed"];
    },
    gen: number,
    keepPicks = false,
  ) {
    const now = Date.now();
    setListReadAt(now);
    setHolds((before) => syncHolds(before, read, now, true, gen, keepPicks));
  }

  async function refresh(
    next: InboxFilters,
    changeSource = false,
    origin = latest.current.origin,
    relayedCursor?: string,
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
      setRelayedOlder("idle");
      publishWindow({
        ...latest.current,
        origin,
        filters: next,
        matches: false,
      });
    }
    setReadError(undefined);
    const result = await networkResult(() =>
      refreshInbox(scope, next, relayedCursor),
    );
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
      setRelayedOlder((before) => (before === "loading" ? "idle" : before));
      return;
    }
    setFocusError(undefined);
    readAnswers(result.value, generation);
    publishWindow({ origin, data: result.value, filters: next, matches: true });
    setReadOverrides({});
    setOlder(result.value.cursor ? "idle" : "done");
    setNewOlder("idle");
    setAlsoOlder("idle");
    setRelayedOlder("idle");
  }

  const replaceOrigin = useEffectEvent(() => {
    if (latest.current.origin === data) return;
    const generation = ++sequence.current;
    windowRead.current = undefined;
    const previous = latest.current.filters;
    const newAddress = addressed && lastAddress.current !== addressed;
    lastAddress.current = addressed;
    if (newAddress) setLeftClosedAddress(undefined);
    const wanted = {
      ...filters,
      unread: previous.unread,
    };
    const changedSelection =
      newAddress ||
      previous.tab !== wanted.tab ||
      previous.resolvedFilter !== wanted.resolvedFilter ||
      previous.agent !== wanted.agent ||
      previous.space !== wanted.space ||
      previous.kind !== wanted.kind ||
      previous.order !== wanted.order;
    if (changedSelection) {
      setClosedCard(undefined);
      select(addressedRecord(data, wanted.tab, addressed, linked));
    } else {
      const prevItem = selectedRef.current;
      if (
        prevItem &&
        "row" in prevItem &&
        (prevItem.row.kind === "question" ||
          prevItem.row.kind === "proposal") &&
        prevItem.row.state === "open"
      ) {
        const prevId = prevItem.row.id;
        const nextRow = requestRowsOf(data).find((row) => row.id === prevId);
        const heldNow = Object.values(holds).some(
          (entry) =>
            entry.state !== "undone" &&
            !entry.target &&
            entry.requestId === prevId,
        );
        // A live refresh for one's own decision can land before its reply does.
        const deciding =
          prevItem.row.kind === "proposal" &&
          [...acceptedWrites.current].some(
            (entry) =>
              entry.pending &&
              entry.row === prevId &&
              entry.intent.kind === "decision",
          );
        if (
          (!nextRow || nextRow.state !== "open") &&
          !answeredHere.current.has(prevId) &&
          !heldNotes.lost.has(prevId) &&
          !heldNow &&
          !deciding
        ) {
          select((before) =>
            before?.position.id === prevId
              ? before
              : {
                  position: {
                    id: prevId,
                    section: wanted.tab === "all" ? "all" : "queue",
                  },
                  source: prevItem,
                },
          );
        }
      }
    }
    if (wanted.unread) {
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
    setRelayedOlder("idle");
    // A page can arrive after a pick even when its read started before the pick.
    readAnswers(data, generation, true);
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
  const joinWaitsOn =
    focusedRequest?.row.state === "open" &&
    !focusedRequest.row.decisions.length &&
    isAgentJoinRequest(focusedRequest.row) &&
    focusedRequest.row.waits_on
      ? { id: focusedRequest.row.id, name: focusedRequest.row.waits_on.name }
      : undefined;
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
  const focusedRelayed = detail?.kind === "relayed" ? detail : undefined;
  const clockRow =
    focusedRequest?.row.id ??
    (focusedRelayed?.item.not_me?.operation === "not_me_request"
      ? focusedRelayed.item.not_me.request.id
      : undefined);
  // The frame's spaces are only as new as the page; an Inbox read can learn of a lost one first.
  const canReadSpace = (space: { id: string } | null) =>
    space === null ||
    (permissions.has("read_content") &&
      (!spacesComplete || frame.spaces.some(({ id }) => id === space.id)) &&
      (current.readableSpaces?.includes(space.id) ?? true));
  const latestHold = (requestId: string) =>
    Object.values(holds).reduce<HoldRecord | undefined>(
      (best, e) =>
        e.state !== "undone" &&
        !e.target &&
        e.requestId === requestId &&
        canReadSpace(e.space) &&
        (!best || Date.parse(e.deadline) > Date.parse(best.deadline))
          ? e
          : best,
      undefined,
    );
  const setHold = (id: string, dl: string, e: HoldMap[string]) => {
    setHolds((b) =>
      holdOf(b, id, dl)?.state === "undone"
        ? b
        : {
            ...b,
            [holdKey(id, dl)]:
              e.state === "held" ? { ...e, acceptedAt: sequence.current } : e,
          },
    );
  };
  const heldEntries = new Map<
    string,
    {
      outcome: Outcome;
      until: number;
      undo: InboxDecisionBinding;
      deadline?: string;
      holdId?: string;
    }
  >();
  const lapsed = new Map<string, Outcome>();
  for (const row of rowRequests) {
    if (row.state !== "open") continue;
    const isFocused = focusedRequest?.row.id === row.id;
    const record = latestHold(row.id);
    if (!record || isPickEnded(row, record)) continue;
    const serverHold =
      row.hold?.kind === "pick" &&
      row.hold.state === "held" &&
      row.hold.id === record.id
        ? row.hold
        : undefined;
    const outcome: Outcome | undefined = serverHold
      ? { verb: "Answered", answer: serverHold.option.label }
      : record.outcome;
    if (!outcome) continue;
    if (record.state === "expired") {
      lapsed.set(row.id, outcome);
      continue;
    }
    const binding =
      (isFocused ? decisionPolicy : decisionActions(row))?.inline?.Answered ??
      record.undo;
    if (!binding) continue;
    heldEntries.set(row.id, {
      outcome,
      until: record.until,
      undo: binding,
      deadline: record.deadline,
      holdId: record.id,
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

  const expireHolds = useEffectEvent((now: number) => {
    const expiredIds = new Set<string>();
    for (const e of Object.values(holds))
      if (e.state === "held" && e.until <= now && canReadSpace(e.space))
        expiredIds.add(e.requestId);
    if (!expiredIds.size) return;
    setHolds((before) =>
      Object.fromEntries(
        Object.entries(before).map(([k, e]) => [
          k,
          e.state === "held" && e.until <= now ? { ...e, state: "expired" } : e,
        ]),
      ),
    );
    if (!latest.current.matches) return;
    if (clockRow && expiredIds.has(clockRow)) refreshAtDeadline();
    else void refresh(latest.current.filters);
  });

  const focusedUpdate = detail?.kind === "update" ? detail : undefined;
  const notMeHoldFor = (list?: NotMe | null, open?: NotMe | null) => {
    const held = heldNotMe(list) ?? heldNotMe(open);
    if (held) return holdOf(holds, held.request.id, held.hold.deadline);
    const shown = open ?? list;
    return shown
      ? Object.values(holds).find(
          (e) =>
            e.state !== "undone" &&
            e.acceptedAt !== undefined &&
            e.target &&
            sameReversal(e.target, shown),
        )
      : undefined;
  };
  const nextHoldUntil = Object.values(holds).reduce<number | undefined>(
    (soonest, entry) =>
      entry.state === "held" &&
      canReadSpace(entry.space) &&
      (soonest === undefined || entry.until < soonest)
        ? entry.until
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
      const view =
        next.tab === "all"
          ? "all"
          : next.resolvedFilter === "relayed"
            ? "relayed"
            : undefined;
      const keys = {
        view,
        sort: next.order === "default" ? undefined : next.order,
        kind: next.kind,
        space: next.space,
        agent: next.agent,
      };
      for (const [key, value] of Object.entries(keys)) {
        if (value) url.searchParams.set(key, value);
        else url.searchParams.delete(key);
      }
      url.searchParams.delete("request");
      url.searchParams.delete("cursor");
      if (url.search !== window.location.search)
        window.history.pushState(null, "", url);
      if (showLinkedNotice) setLeftClosedAddress(addressed);
      setClosedCard(undefined);
      select(undefined);
      void refresh(next, true);
    });
  }

  const handlePopState = useEffectEvent(() => {
    const inboxPath = new URL(
      basedRouteHref(webBase, "inbox") ?? "/inbox",
      window.location.origin,
    ).pathname;
    if (window.location.pathname !== inboxPath) return;
    const basePrefix = inboxPath.replace(/\/inbox$/u, "");
    const params = new URLSearchParams(window.location.search);
    const ns = params.get("namespace");
    if (ns && ns !== scope.namespace && ns !== scope.namespaceId) return;
    if (linkedClosed !== undefined)
      setLeftClosedAddress(
        params.get("request") === addressed ? undefined : addressed,
      );
    const rawView = params.get("view");
    const tab = rawView === "all" ? "all" : "waiting";
    const resolvedFilter =
      tab === "waiting" && rawView === "relayed" ? "relayed" : undefined;
    const rawSort = params.get("sort");
    const order =
      rawSort === "oldest" ||
      (tab === "waiting" && (rawSort === "space" || rawSort === "kind"))
        ? rawSort
        : "default";
    const rawSpace = params.get("space") ?? undefined;
    let space: string | undefined;
    if (rawSpace) {
      const matched = frame.spaces.find((entry) => {
        if (entry.id === rawSpace) return true;
        const path = new URL(entry.href, window.location.origin).pathname;
        const stripped =
          basePrefix && path.startsWith(basePrefix + "/")
            ? path.slice(basePrefix.length)
            : path;
        const match = matchRoute(stripped, pageRoutes);
        return match?.id === "space" && match.params.space === rawSpace;
      });
      if (matched) {
        space = matched.id;
      } else {
        const spaceId = z.uuidv7().safeParse(rawSpace).data;
        if (spaceId) space = spaceId;
        else {
          refreshPage();
          return;
        }
      }
    }
    const rawAgent = params.get("agent") ?? undefined;
    const agent = z.uuidv7().safeParse(rawAgent).data;
    const kind = params.get("kind") || undefined;
    const nextCursor =
      resolvedFilter === "relayed"
        ? params.get("cursor") || undefined
        : undefined;
    const next: InboxFilters = {
      tab,
      resolvedFilter,
      order,
      space,
      agent,
      kind,
    };
    const prev = latest.current.filters;
    if (
      prev.tab === next.tab &&
      prev.resolvedFilter === next.resolvedFilter &&
      prev.order === next.order &&
      prev.space === next.space &&
      prev.agent === next.agent &&
      prev.kind === next.kind &&
      !nextCursor
    )
      return;
    setClosedCard(undefined);
    select(undefined);
    void refresh(next, true, latest.current.origin, nextCursor);
  });
  useEffect(() => {
    window.addEventListener("popstate", handlePopState);
    return () => {
      window.removeEventListener("popstate", handlePopState);
    };
  }, []);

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
    setHolds((before) => syncHolds(before, result.value, Date.now(), false));
    publishWindow({ ...current, data: merge(current.data, result.value) });
    setState(
      result.value.cursor ||
        result.value.newWorkCursor ||
        result.value.alsoDecideHasMore ||
        result.value.relayedCursor
        ? "idle"
        : "done",
    );
    return result.value;
  }

  function loadRelayed() {
    const cursor = latest.current.data.relayedCursor;
    void loadPage(
      cursor ? { tab: "relayed", cursor } : undefined,
      setRelayedOlder,
      appendRelayed,
    );
  }

  function loadOlder() {
    void loadPage(latest.current.data.cursor, setOlder, appendPage);
  }

  async function loadNextWaiting() {
    const known = new Set(
      latest.current.data.waiting?.items.map(({ id }) => id),
    );
    let cursor = latest.current.data.cursor;
    while (cursor?.tab === "waiting") {
      const page = await loadPage(cursor, setOlder, appendPage);
      if (!page) return;
      const row = page.waiting?.items.find(
        (item) =>
          !(item.hold?.kind === "pick" && item.hold.state === "held") &&
          !known.has(item.id),
      );
      if (row) return row.id;
      cursor = page.cursor;
    }
    return null;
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

  function recordError(row: string, detail?: ClientProblem) {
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
    if (
      accepted.pending ||
      (isDecision(accepted.intent) && heldNotes.locked(accepted.row))
    )
      return false;
    accepted.pending = true;
    const { intent, key, row } = accepted;
    const outcomeId =
      intent.kind === "not-me" && intent.phase === "confirm"
        ? reversalOutcomeId(intent.target, intent.proposalId)
        : undefined;
    clearRefusal(outcomeId ?? row);
    try {
      const decision = isDecision(intent);
      const targets = decisionTargets(intent, row);
      const offline = decision && !accepted.askOnly && !navigator.onLine;
      if (
        decision &&
        !offline &&
        !selection &&
        selected &&
        selectedView?.id === row
      )
        select({ position: selectedView, source: selected });
      const prepared =
        offline || accepted.execute || accepted.askOnly
          ? undefined
          : await networkResult(() => prepare(intent, key));
      if (
        decision &&
        (offline || (prepared?.ok === false && prepared.code === "unavailable"))
      ) {
        heldNotes.notSent(targets, outcomeId);
        acceptedWrites.current.delete(accepted);
        finishApprovalResume(key);
        return false;
      }
      if (prepared?.ok && !("kind" in prepared.value) && !decision) {
        accepted.execute = prepared.value.execute;
      }
      const execute =
        accepted.execute ??
        (prepared?.ok && !("kind" in prepared.value)
          ? prepared.value.execute
          : undefined);
      if (decision && resumedKey.current === key && execute) {
        const resume = readResume(key, isInboxApprovalResume);
        if (resume) {
          const sent: InboxApprovalResume = { ...resume, sent: true };
          saveResume(sent);
        }
      }
      const response: InboxSubmission | "accepted" | undefined =
        prepared && !prepared.ok
          ? prepared
          : prepared?.ok && "kind" in prepared.value
            ? { ok: true, value: prepared.value }
            : decision
              ? await heldNotes.run(targets, key, execute, outcomeId)
              : execute && (await networkResult(execute));
      if (response && response !== "accepted" && !response.ok) {
        if (response.code === "unavailable" && !decision) {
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
        if (
          response.code === "session.fresh_sign_in_required" &&
          intent.kind === "decision" &&
          intent.operation === "approve_request" &&
          resumedKey.current !== key
        ) {
          const entry: InboxApprovalResume = {
            action: "approveInboxRequest",
            key,
            viewerId: scope.viewer,
            namespaceId: scope.namespaceId,
            request: intent.request,
            targetId: intent.targetId,
            bound: intent.bound,
            made: Date.now(),
          };
          const saved = saveResume(entry);
          const returnUrl = new URL(window.location.href);
          returnUrl.searchParams.set("request", intent.request.id);
          window.history.replaceState(null, "", returnUrl);
          window.location.assign(
            freshSignInUrl(webBase, saved ? { resumeKey: key } : undefined),
          );
          return false;
        }
        finishApprovalResume(key);
        const openRow =
          selectedRef.current && "row" in selectedRef.current
            ? selectedRef.current.row
            : undefined;
        const reason =
          intent.kind === "decision" &&
          !intent.undo &&
          openRow?.id === row &&
          (openRow.kind === "question" || openRow.kind === "approval")
            ? closedQuestionReason(response.code)
            : undefined;
        if (reason && openRow && selectedRef.current) {
          acceptedWrites.current.delete(accepted);
          setFailedWrites((previous) =>
            previous.filter((item) => item.accepted !== accepted),
          );
          pinClosed(selectedRef.current, reason, openRow.asker.name);
          void refresh(latest.current.filters);
          return false;
        }
        const problem: ClientProblem = {
          kind: "refusal",
          intent: intent.kind,
          messageKey: response.messageKey,
          detail: response.detail,
          fieldErrors:
            "fieldErrors" in response ? response.fieldErrors : undefined,
          fallback: "web.catchUp.inbox.saveFailed",
          brand: true,
          short:
            response.code === "request.preview_changed"
              ? "web.catchUp.inbox.nothingApplied"
              : undefined,
        };
        recordError(outcomeId ?? row, problem);
        if (!outcomeId && !(intent.kind === "decision" && intent.undo))
          setReceipt({ row, message: problem, refused: true });
        acceptedWrites.current.delete(accepted);
        setFailedWrites((previous) =>
          previous.filter((item) => item.accepted !== accepted),
        );
        // A refused pick rereads too, to show the pick another tab holds.
        if (decision || refreshErrorCodes.has(response.code))
          void refresh(latest.current.filters);
        return false;
      }
      const receipt = response === "accepted" ? undefined : response?.value;
      if (
        isRequestDecision(intent) &&
        (response === "accepted" ||
          (receipt?.kind === "write" && receipt.value.outcome === "done"))
      ) {
        answeredHere.current.add(row);
        setClosedCard((before) =>
          before?.id === row && before.reason === "decided"
            ? undefined
            : before,
        );
      }
      acceptedWrites.current.delete(accepted);
      setFailedWrites((previous) =>
        previous.filter((item) => item.accepted !== accepted),
      );
      finishApprovalResume(key);
      if (response) accepted.respond(receipt);
      if (!response || (decision && (!receipt || receipt.kind === "write"))) {
        const focused = selectedRef.current;
        if (response && focused && itemId(focused) === row) {
          // An accepted Undo leaves the choices as they were; clearing the record loses a quick press.
          if (intent.kind === "decision" && intent.undo) {
            focusSequence.current++;
            setFocusAttempt((before) => before + 1);
          } else rerunFocus();
        }
        void refresh(latest.current.filters);
      }
      return Boolean(response);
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

  function finishApprovalResume(key: string) {
    dropResume(key);
    if (new URL(window.location.href).searchParams.get("resume") === key)
      stripResumeParam();
  }

  const resumeApproval = useEffectEvent(() => {
    pruneResumes();
    const key = new URL(window.location.href).searchParams.get("resume");
    if (!key || resumedKey.current === key) return;
    resumedKey.current = key;
    const entry = readResume(key, isInboxApprovalResume);
    if (!entry) {
      stripResumeParam();
      return;
    }
    if (
      entry.viewerId !== scope.viewer ||
      entry.namespaceId !== scope.namespaceId
    ) {
      finishApprovalResume(key);
      setReceipt({
        row: entry.request.id,
        message: {
          kind: "key",
          key:
            entry.viewerId !== scope.viewer
              ? "web.catchUp.inbox.resumeAccountChanged"
              : "web.catchUp.inbox.decisionChanged",
        },
        refused: true,
      });
      return;
    }
    const accepted: Accepted = {
      intent: {
        kind: "decision",
        operation: "approve_request",
        request: entry.request,
        targetId: entry.targetId,
        bound: entry.bound,
        fields: {},
      },
      key,
      row: entry.request.id,
      askOnly: entry.sent,
      pending: false,
      respond: () => {
        setReceipt({
          row: entry.request.id,
          message: { kind: "key", key: "web.catchUp.inbox.decisionRecorded" },
          refused: false,
        });
      },
    };
    acceptedWrites.current.add(accepted);
    void send(accepted);
  });

  useEffect(() => {
    const timer = setTimeout(() => {
      resumeApproval();
    });
    return () => {
      clearTimeout(timer);
    };
  }, [scope.viewer, scope.namespaceId]);

  function accept(
    intent: InboxIntent,
    row: string,
    respond: Accepted["respond"],
  ) {
    if (
      isDecision(intent) &&
      decisionTargets(intent, row).some(heldNotes.locked)
    )
      return Promise.resolve(false);
    const earlier = [...acceptedWrites.current].filter(
      (accepted) => accepted.row === row,
    );
    const same = earlier.find((accepted) =>
      sameSubmission(accepted.intent, intent),
    );
    if (same) {
      if (same.pending || isDecision(intent) || intent.kind !== "decision")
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
    deadline?: string,
    held?: string,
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
      deadline,
      ...(held !== undefined && { held }),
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
      if (result?.kind === "goal-preview") {
        setGoalConsent({ intent, preview: result.preview });
      } else if (result?.kind === "goal-changed") {
        if (refreshed)
          recordError(intent.request.id, {
            kind: "key",
            key: "web.catchUp.inbox.checksChangedAgain",
          });
        else void restartGoal(intent);
      } else if (
        result?.kind === "write" &&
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
        if (result?.kind === "goal-changed") {
          void restartGoal(consent.intent);
        } else if (!result || result.kind === "write") {
          setGoalConsent(undefined);
          if (!result) return;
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
      case "not_yet_goal": {
        const revision =
          focusedRequest?.row.id === subject.id &&
          focusedRequest.target?.kind === "goal"
            ? focusedRequest.target.revision
            : undefined;
        const requestVersion =
          focusedRequest?.row.id === subject.id
            ? focusedRequest.row.target?.version
            : undefined;
        if (revision === undefined || requestVersion === undefined) return;
        fields = { reason: raw, revision, requestVersion };
        break;
      }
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
    const heldForDecision =
      (binding.operation === "answer_request" &&
        details?.pickedOptionId === undefined) ||
      binding.operation === "decline_request"
        ? heldEntries.get(subject.id)?.holdId
        : undefined;
    const intent = decisionIntent(
      subject,
      binding,
      fields,
      undefined,
      undefined,
      heldForDecision,
    );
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
    let applied: InboxDecisionResult | true | undefined;
    await accept(intent, subject.id, (result) => {
      if (result && result.kind !== "write") return;
      if (
        intent.operation === "approve_knowledge" ||
        intent.operation === "decline_knowledge" ||
        intent.operation === "dismiss_knowledge"
      ) {
        answeredHere.current.add(subject.id);
        setClosedCard((before) =>
          before?.id === subject.id ? undefined : before,
        );
      }
      if (!result) {
        applied = true;
        details?.onRecorded?.();
        return;
      }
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
              when: activityTime(locale, Date.now(), 0, displayTimeZone).clock,
              byReader: true,
            };
      if (hold?.kind === "pick") {
        const until = deadlineOf(hold);
        applied = { outcome, held: { until }, undo: binding };
        setHold(subject.id, hold.deadline, {
          id: hold.id,
          state: "held",
          requestId: subject.id,
          deadline: hold.deadline,
          until,
          outcome,
          undo: binding,
          space: focusedRequest?.row.space ?? null,
        });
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
          applied = terminal;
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
          if (proposal && review?.kind === "knowledge") {
            settledProposalIds.current.add(proposal.id);
            // The rest of a batch can still close under the reader, who must see it happen.
            if (
              review.proposals.some(
                (other) =>
                  other.state === "open" &&
                  !settledProposalIds.current.has(other.id),
              )
            )
              answeredHere.current.delete(subject.id);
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
          }
          setReceipt({
            row: subject.id,
            message:
              value.detail !== undefined
                ? { kind: "raw", text: value.detail }
                : { kind: "key", key: "web.catchUp.inbox.decisionRecorded" },
            refused: false,
          });
          details?.onRecorded?.();
        } else {
          if (intent.operation === "decline_request") details?.onRecorded?.();
          applied = terminal;
        }
      }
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
    held?: string,
  ) {
    const { row, target, source, space, proposalId } = next;
    return accept(
      {
        kind: "not-me",
        source,
        target,
        proposalId,
        space,
        phase,
        preview: items,
        ...(held !== undefined && { held }),
      },
      row,
      (result) => {
        if (result?.kind === "preview" || result?.kind === "preview-changed") {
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
        } else if (
          !result ||
          (result.kind === "write" && result.value.outcome === "done")
        ) {
          const hold = result?.value.hold;
          setPreview(undefined);
          if (
            !proposalId &&
            hold?.kind === "not_me" &&
            hold.state === "held" &&
            target.operation === "not_me_request"
          ) {
            const held = nmHold(
              {
                ...target,
                mode: "hold",
                state: "held",
                hold: { ...hold, state: "held" },
              },
              space,
              source,
              Date.now(),
            );
            if (held) setHold(held.requestId, held.deadline, held);
          } else {
            const done = heldNotMe(target);
            if (done)
              setHold(done.request.id, done.hold.deadline, { state: "undone" });
          }
        }
      },
    );
  }

  // Only the view's own buttons run in its queue, which reports a thrown send.
  async function takeBackFromLink({
    subject,
    binding,
  }: NonNullable<typeof linkedTakeBack>) {
    try {
      return await reversal(subject, binding, false);
    } catch {
      recordError(subject.id, {
        kind: "key",
        key: "web.catchUp.inbox.saveFailedRetry",
      });
      return false;
    }
  }

  function reversal(
    subject: InboxSubject,
    binding: InboxDecisionBinding,
    undo: boolean,
  ) {
    const listed = undo
      ? Object.values(holds).find(
          (e): e is HoldRecord =>
            e.state === "held" &&
            e.target?.request.id === binding.targetId &&
            e.target?.decision === binding.version,
        )
      : undefined;
    if (
      listed?.focus &&
      listed.target &&
      (!selected || itemId(selected) !== subject.id || !detail)
    ) {
      if (!scoped(subject, subject.id, listed.space?.id)) return;
      const { focus: src, target, space } = listed;
      return reverse(
        { source: src, target, space, row: subject.id },
        "undo",
        undefined,
        listed.id ?? target.hold.id,
      );
    }
    const space =
      detail?.kind === "request"
        ? detail.row.space
        : detail?.kind === "relayed"
          ? detail.item.space
          : detail?.update.space;
    if (
      !selected ||
      !scoped(subject, itemId(selected), space?.id) ||
      !detail?.navigation ||
      !routeIsVisible(detail.navigation, "inbox") ||
      (detail.kind === "update" && !canReverseUpdate(detail)) ||
      (detail.kind === "relayed" && !canReverseRelayed(detail))
    )
      return;
    const currentTarget =
      detail.kind === "update"
        ? detail.update.not_me
        : detail.kind === "relayed"
          ? detail.item.not_me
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
    const active =
      undo &&
      currentTarget?.operation === "not_me_request" &&
      currentTarget.state === "held"
        ? holdOf(holds, currentTarget.request.id, currentTarget.hold.deadline)
        : undefined;
    const target = undo && listed?.target ? listed.target : currentTarget;
    if (
      !target ||
      target.state !== (undo ? "held" : "available") ||
      (undo && (active?.state === "expired" || active?.state === "undone"))
    )
      return;
    const exact = reversalBinding(target);
    if (
      exact.operation !== binding.operation ||
      exact.version !== binding.version ||
      exact.targetId !== binding.targetId
    )
      return;
    const held =
      undo && target.operation === "not_me_request" && target.state === "held"
        ? active?.state === "held" && active.id
          ? active.id
          : target.hold.id
        : undefined;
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
      undefined,
      held,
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

  function undo(subject: InboxSubject, binding: InboxDecisionBinding) {
    const entry = heldEntries.get(subject.id);
    const deadline = entry?.deadline;
    const intent = decisionIntent(
      subject,
      binding,
      {},
      true,
      deadline,
      entry?.holdId,
    );
    if (!intent) return false;
    return accept(intent, subject.id, () => {
      answeredHere.current.delete(subject.id);
      if (deadline) setHold(subject.id, deadline, { state: "undone" });
    });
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
      webBase,
    );
  const outcomeOf = (row: InboxRequest) =>
    resolutionOutcome(t, row, reader, {
      locale,
      now: time,
      timeZone: displayTimeZone,
    });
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
  const takenBackSet = new Set<string>();
  function applyHold(
    act: ReturnType<typeof requestRowActivity>,
    hold: HoldMap[string] | undefined,
    canReverse: boolean,
  ) {
    if (hold?.state === "undone") {
      if (act.receipt?.undoTakeBack)
        act.receipt = { ...act.receipt, undoTakeBack: undefined };
      return act;
    }
    if (!hold || !canReadSpace(hold.space)) return act;
    takenBackSet.add(act.id);
    act.outcomeState = undefined;
    act.state = t("web.catchUp.inbox.takenBack");
    act.receipt = {
      ...(act.receipt ?? { verb: "", text: "", channel: "" }),
      takeBack: undefined,
      undoTakeBack:
        hold.state === "held" && canReverse && hold.target
          ? reversalBinding(hold.target)
          : undefined,
    };
    return act;
  }
  function showUpdate(
    update: Extract<InboxItem, { update: unknown }>["update"],
  ) {
    const show =
      focusedUpdate?.update.id === update.id ? focusedUpdate : undefined;
    const hold = notMeHoldFor(update.not_me, show?.update.not_me);
    return applyHold(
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
      hold,
      show ? canReverseUpdate(show) : hold?.state === "held",
    );
  }
  function showRequest(row: InboxRequest) {
    const actual = actualRow(row);
    const isFocused = focusedRequest?.row.id === row.id;
    const hold =
      actual.proposals.length < 2
        ? notMeHoldFor(
            row.resolution?.not_me,
            isFocused ? focusedRequest.row.resolution?.not_me : undefined,
          )
        : undefined;
    const canReverse = isFocused
      ? focusedRequest.canDecide
      : hold?.state === "held";
    return applyHold(
      requestRowActivity(
        actual,
        viewRow(row),
        time,
        canReverse,
        outcomeOf(actual),
        t,
        reader,
      ),
      hold,
      canReverse,
    );
  }
  function showRelayed(
    relayed: Extract<InboxItem, { relayed: unknown }>["relayed"],
  ) {
    const show =
      focusedRelayed?.item.id === relayed.id ? focusedRelayed : undefined;
    const hold = notMeHoldFor(relayed.not_me, show?.item.not_me);
    const canReverse = show ? canReverseRelayed(show) : hold?.state === "held";
    return applyHold(
      relayedDecisionActivity(
        relayed,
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
        canReverse,
      ),
      hold,
      canReverse,
    );
  }
  const relayedRows = relayedItems.map(showRelayed);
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
    if ("row" in item && item.row.state !== "open")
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
  const latestMoveIndex =
    focusedRow &&
    focusedRow.state === "open" &&
    focusedRow.hand_offs.length > 0 &&
    focusedRow.hand_offs.at(-1)?.not_me === null &&
    movedReasonForRequest(t, true, focusedRow.hand_offs, reader) !== undefined
      ? focusedRow.hand_offs.length - 1
      : -1;
  const history =
    focusedRow &&
    [
      ...focusedRow.hand_offs
        .map((entry, index) => ({ entry, index }))
        .filter(({ index }) => index !== latestMoveIndex)
        .map(({ entry }) => {
          const { label, actor, text } = handOffHistoryEntry(t, entry);
          return {
            at: entry.at,
            label,
            actor,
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
  const selectedView = showLinkedNotice
    ? undefined
    : (selection?.position ??
      (selectedId
        ? {
            id: selectedId,
            section:
              query.tab === "all"
                ? ("all" as const)
                : resolved.some(({ id }) => id === selectedId) ||
                    relayedItems.some(({ id }) => id === selectedId)
                  ? ("resolved" as const)
                  : ("queue" as const),
          }
        : undefined));
  const editorRow =
    focusedRow ?? (selected && "row" in selected ? selected.row : undefined);
  const editor = editorRow?.state === "open" &&
    windowState.matches &&
    (isClosedCard ||
      (!lostSelectedSpace &&
        !(focusError?.source === selected && focusError?.missing) &&
        (focusedRow === undefined || focusedRequest?.canDecide) &&
        (!editorRow.space || permissions.has("read_content")))) && {
      id: editorRow.id,
      key: [
        scope.viewer,
        scope.namespaceId,
        query.tab,
        editorRow.space?.id ?? "",
        editorRow.id,
        editorRow.target?.kind ?? "",
        editorRow.target?.id ?? "",
        // An entry edit moves this version; a new pane would drop the text being read.
        editorRow.target?.kind === "entry"
          ? ""
          : String(editorRow.target?.version ?? ""),
        editorRow.waits_on?.id ?? "",
      ]
        .map((value) => `${String(value.length)}:${value}`)
        .join(""),
      ready: focusedRow,
    };
  const focusedActivity =
    !matched &&
    (!lostSelectedSpace || isClosedCard) &&
    selection &&
    selected &&
    !(focusError?.source === selected && focusError.missing)
      ? "row" in selected
        ? showRequest(selected.row)
        : "relayed" in selected
          ? showRelayed(selected.relayed)
          : showUpdate(selected.update)
      : undefined;
  if (
    focusedActivity?.updateId &&
    !(readOverrides[focusedActivity.id] ?? !focusedActivity.unread)
  )
    unread.add(focusedActivity.id);
  if (focusedRequest && focusedRequest.row.state !== "open")
    outcomes[focusedRequest.row.id] = outcomeOf(focusedRequest.row);
  else if (
    isClosedCard &&
    selected &&
    "row" in selected &&
    selected.row.state !== "open"
  )
    outcomes[selected.row.id] = outcomeOf(selected.row);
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
  const closed =
    focusedRow?.kind === "proposal" &&
    focusedRow.target?.kind === "goal" &&
    focusedRow.state !== "open"
      ? focusedRow.id
      : undefined;
  const liveErrors = Object.entries(errorRows).filter(
    ([id, text]) => id !== closed || text.intent !== "decision",
  );
  const shownErrors = Object.fromEntries(
    liveErrors.map(([id, text]) => [id, showText(t, text)]),
  );
  const shortErrors = Object.fromEntries(
    liveErrors.flatMap(([id, text]) =>
      text.kind === "refusal" && text.short ? [[id, t(text.short)]] : [],
    ),
  );
  const shownReceipt =
    receipt && (receipt.row !== closed || receipt.message.intent !== "decision")
      ? {
          ...receipt,
          message: showText(t, receipt.message),
        }
      : undefined;
  const reversalId =
    preview && reversalOutcomeId(preview.target, preview.proposalId);
  let reversalOutcome: WriteOutcome | undefined = heldNotes.outcome(reversalId);
  if (preview && !sendingPreview && !reversalOutcome) {
    const refusal = shownErrors[reversalId ?? preview.row];
    if (refusal) reversalOutcome = { kind: "refused", message: refusal };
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
            outcome={heldNotes.outcome(goalConsent.intent.request.id)}
            error={
              sendingPreview
                ? undefined
                : shownErrors[goalConsent.intent.request.id]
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
              confirmDisabled={
                errorRows[reversalId ?? preview.row]?.intent === "not-me"
              }
              finalFocus={
                preview.proposalId
                  ? () =>
                      document.querySelector<HTMLButtonElement>(
                        `button[data-not-me-proposal="${CSS.escape(preview.proposalId ?? "")}"]:not(:disabled)`,
                      ) ??
                      document.querySelector<HTMLElement>("[data-pane-heading]")
                  : undefined
              }
              outcome={reversalOutcome}
              onConfirm={() => {
                setSendingPreview(true);
                void reverse(preview, "confirm", preview.items).finally(() => {
                  setSendingPreview(false);
                });
              }}
              onClose={() => {
                setPreview(undefined);
                clearRefusal(reversalId ?? preview.row);
                if (reversalId) recordError(preview.row);
              }}
            />
          ),
        }
      : heldQuestion
        ? {
            id: heldQuestion.subject.id,
            content: (
              <TakeBackDialog
                effects={[]}
                phone={phone}
                pending={sendingPreview}
                confirmDisabled={
                  errorRows[heldQuestion.subject.id]?.intent === "not-me"
                }
                outcome={
                  heldNotes.outcome(heldQuestion.subject.id) ??
                  (!sendingPreview && shownErrors[heldQuestion.subject.id]
                    ? {
                        kind: "refused",
                        message: shownErrors[heldQuestion.subject.id],
                      }
                    : undefined)
                }
                onConfirm={() => {
                  setSendingPreview(true);
                  void takeBackFromLink(heldQuestion).then((sent) => {
                    setSendingPreview(false);
                    if (sent !== false)
                      setClosedQuestion(heldQuestion.subject.id);
                  });
                }}
                onClose={() => {
                  setClosedQuestion(heldQuestion.subject.id);
                  clearRefusal(heldQuestion.subject.id);
                }}
              />
            ),
          }
        : undefined;
  const writeRetries = failedWrites
    .filter(
      ({ accepted }) =>
        !(closedCard?.reason === "no-access" && closedCard.id === accepted.row),
    )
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
    showLinkedNotice ||
    Boolean(inboxBanner) ||
    Boolean(lostAccess && !lostClosed);
  const combinedBanner =
    lostBanner && inboxBanner ? (
      <>
        {lostBanner}
        {inboxBanner}
      </>
    ) : (
      (lostBanner ?? inboxBanner)
    );

  const childNotMe: ProposalNotMeControl | undefined =
    focusedRequest?.canDecide &&
    !focusedRequest.navigation?.writesClosed &&
    selected &&
    "request" in readFocus(selected)
      ? {
          refresh: () => {
            rerunFocus();
            void refresh(latest.current.filters);
          },
          keepHold: holdMove,
          async run(requestId, proposalId, target) {
            if (
              !navigator.onLine ||
              focusedRequest.row.id !== requestId ||
              itemId(selected) !== requestId
            )
              return;
            const phase =
              target.state === "held"
                ? "undo"
                : target.operation === "not_me_request" &&
                    target.mode === "hold"
                  ? "hold"
                  : "preview";
            await reverse(
              {
                source: readFocus(selected),
                target,
                space: focusedRequest.row.space,
                row: requestId,
                proposalId,
              },
              phase,
            );
          },
        }
      : undefined;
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
      linkedClosed={showLinkedNotice ? linkedClosed : undefined}
      linkedClosedId={showLinkedNotice ? addressed : undefined}
      hasBanner={hasOpenBanner}
      joinWaitsOn={joinWaitsOn}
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
            solo={
              !hasOpenBanner &&
              !joinWaitsOn &&
              !waitingRows.length &&
              !resolvedRows.length &&
              !updates.length
            }
            emptyTitle={inboxEmptyTitle(
              t,
              frame.namespace.name,
              joinWaitsOn?.name,
            )}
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
      resolvedFilter={query.resolvedFilter ?? "recent"}
      onResolvedFilterChange={(next) => {
        changeFilters({
          ...query,
          tab: "waiting",
          resolvedFilter: next === "relayed" ? "relayed" : undefined,
        });
      }}
      relayed={windowState.matches ? relayedRows : []}
      relayedTotal={windowState.matches ? current.relayed?.total : undefined}
      relayedOlder={
        windowState.matches &&
        query.resolvedFilter === "relayed" &&
        relayedItems.length > 0 &&
        (current.relayedCursor || relayedOlder === "done")
          ? relayedOlder
          : undefined
      }
      onLoadRelayed={loadRelayed}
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
      inboxPaneDetails={
        focusedRequest?.paneDetails
          ? { [focusedRequest.row.id]: focusedRequest.paneDetails }
          : empty
      }
      readTime={(minutes) =>
        activityTime(locale, time, minutes, displayTimeZone)
      }
      count={serverHead?.total ?? frame.counts.waiting}
      head={head}
      markThrough={currentWindow ? newest?.id : undefined}
      errors={shownErrors}
      shortErrors={shortErrors}
      heldNotes={heldNotes.notes}
      lostReplies={heldNotes.lost}
      focusRetry={retryFocus || undefined}
      writeRetries={writeRetries}
      readError={readError && showText(t, readError)}
      receipt={shownReceipt}
      closed={closedCard}
      canReadSpace={canReadSpace}
      onLeaveLinkedClosed={() => {
        setLeftClosedAddress(addressed);
        replaceRequestAddress();
      }}
      onCloseClosed={(id) => {
        if (new URL(window.location.href).searchParams.get("request") === id)
          replaceRequestAddress();
        setClosedCard((before) => (before?.id === id ? undefined : before));
        select((before) => (before?.position.id === id ? undefined : before));
        if (selectedRef.current && itemId(selectedRef.current) === id)
          evictRow(id);
      }}
      recordDialog={recordDialog}
      proposalNotMe={childNotMe}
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
      takenBack={takenBackSet}
      decisions={decisions}
      shortcutsEnabled={frame.singleKeyShortcuts}
      initiallyOpen={Boolean((addressed ?? notMe) && selection)}
      initiallyResolved={query.resolvedFilter === "relayed"}
      older={older}
      onTabChange={(tab) => {
        changeFilters({
          tab,
          resolvedFilter: undefined,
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
      onReset={() => {
        changeFilters({
          tab: query.tab,
          resolvedFilter: query.resolvedFilter,
          order: "default",
        });
      }}
      viewerId={scope.viewer}
      onSelect={(next) => {
        const source =
          windowItems(latest.current.data, latest.current.filters.tab).find(
            (item) => itemId(item) === next.id,
          ) ?? rows.find((item) => itemId(item) === next.id);
        if (!source) return;
        if (showLinkedNotice) setLeftClosedAddress(addressed);
        select({ position: next, source });
        replaceRequestAddress(
          "row" in source &&
            (source.row.kind === "question" || source.row.kind === "approval")
            ? source.row.id
            : undefined,
        );
        // A record that closed with a message may be picked again.
        if (selectedId !== next.id || receipt?.closed) setReceipt(undefined);
        if (selectedId !== next.id) {
          setClosedCard(undefined);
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
      onLeaveOutcome={(id) => {
        if (new URL(window.location.href).searchParams.get("request") === id)
          replaceRequestAddress();
        setReceipt(undefined);
      }}
      onReadChange={mark}
      onMarkAllRead={mark}
      onLoadOlder={loadOlder}
      onLoadNextWaiting={
        current.cursor?.tab === "waiting" ? loadNextWaiting : undefined
      }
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
