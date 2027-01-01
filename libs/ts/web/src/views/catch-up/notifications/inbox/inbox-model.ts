import type { ProposalNotMeControl } from "../../../../api/proposal-decision";
import type { Formats } from "@lorebay/ui/format";
import type { LoadMoreState } from "@lorebay/ui/load-more";
import type { Translate } from "@lorebay/ui/messages";
import type { ReactNode } from "react";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import type { KindActor } from "@lorebay/ui/kind-mark";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import type {
  ManagementMode,
  RequestTransfer,
} from "../../../spaces/requests/hand-off/hand-off-view";
import type {
  ClosedQuestion,
  DecisionDetails,
  HeldPick,
  Outcome,
  Receipt,
  Request,
  Settled,
} from "../../../spaces/requests/request";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import type { KnowledgeReview } from "../../../../api/decision-review";
import type { GoalDecisionResult } from "../../../spaces/goals/confirm-achieved/confirm-achieved-view";
import type { AppFrameProps } from "../../../../shell/app-frame";
import type { Activity, ReadActivityTime } from "./activity";

export type InboxTab = "waiting" | "all";
export type InboxFilterChoices = {
  id: string;
  label: string;
  options: readonly { value: string; label: string }[];
};
export type InboxOrder = "default" | "oldest" | "space" | "kind";
export type InboxSelection = {
  id: string;
  section: "queue" | "resolved" | "all";
};
export type InboxWriteRetry = {
  id: string;
  key: string;
  /** What the person tried, such as "Mark all read". */
  action: string;
  detail: string;
  run: () => void;
  disabled?: boolean;
  /** This write is being sent again. */
  sending?: boolean;
};
export type InboxWriteReceipt = {
  row: string;
  message: string;
  refused: boolean;
  /** The record closed, so focus has to move to the page's heading. */
  closed?: boolean;
};
export type InboxStatus =
  "ready" | "loading" | "list-error" | "stale" | "no-access";
export type OlderStatus = "idle" | "loading" | "error" | "done";
export const pagingStates = {
  idle: "more",
  loading: "loading",
  error: "failed",
  done: "end",
} as const satisfies Record<OlderStatus, LoadMoreState>;
export type InboxFrameOptions = Omit<
  AppFrameProps,
  | "children"
  | "counts"
  | "released"
  | "restrictedTo"
  | "area"
  | "title"
  | "onInboxKey"
  | "onInboxNavigate"
  | "scrollPhoneWorkspace"
  | "singleKeyShortcuts"
  | "onSingleKeyShortcutsChange"
>;

type FramedInbox = {
  frame: InboxFrameOptions;
  singleKeyShortcuts: boolean;
  onSingleKeyShortcutsChange: (enabled: boolean) => void;
  counts: AppFrameProps["counts"];
};

type UnframedInbox = {
  [Field in keyof FramedInbox]?: never;
};

export type InboxViewProps = InboxContentProps & (FramedInbox | UnframedInbox);

interface InboxContentProps {
  namespaceId: string;
  /** Immutable viewer ID used to isolate saved Display preferences. */
  viewerId?: string;
  inboxBanner?: ReactNode;
  linkedClosed?: "stale" | "withdrawn";
  linkedClosedId?: string;
  /** Whether a banner is currently open (distinct while a dismissed banner finishes collapsing). */
  hasBanner?: boolean;
  /** In place of the empty Waiting on you, above the resolved requests. */
  emptyCard?: ReactNode;
  /** An offer also gives way while "You can also decide" holds a request. */
  emptyCardIsOffer?: boolean;
  /** Empty-state cards (works/agents) also give way while an "also decide" request is open. */
  emptyCardSaysNothingWaiting?: boolean;
  /** The open join request the reader can't answer, and who it waits on. */
  joinWaitsOn?: { id: string; name: string };
  inboxPaneDetails?: Readonly<Record<string, ReactNode>>;
  navigation: RouteNavigation;
  webBase?: string;
  backHref?: string;
  homeHref?: string;
  phone: boolean;
  requests: readonly Request[];
  outcomes: Readonly<Record<string, Outcome | undefined>>;
  heldPicks: Readonly<Record<string, HeldPick | undefined>>;
  recentOutcomes: ReadonlySet<string>;
  settledChanges: Readonly<Record<string, Settled | undefined>>;
  /** The All window in the caller’s merged order, including requests. */
  updates: readonly Activity[];
  addressedActivity?: Activity;
  focusedActivity?: Activity;
  resolved: readonly Activity[];
  resolvedFilter?: "recent" | "relayed";
  onResolvedFilterChange?: (next: "recent" | "relayed") => void;
  relayed?: readonly Activity[];
  relayedTotal?: number;
  relayedOlder?: OlderStatus;
  onLoadRelayed?: () => void;
  unread: ReadonlySet<string>;
  spaces: Readonly<Record<string, { name: string; href: string }>>;
  actors: Readonly<Record<string, KindActor>>;
  /** Current org mark used for org-scoped rows without an actor. */
  org?: KindActor;
  provenance: Readonly<Record<string, readonly ProvenanceSegment[]>>;
  readTime: ReadActivityTime;
  /** Waiting total for this namespace, independent of the loaded window. */
  count: number;
  head?: { alsoDecide?: number; resolved?: number };
  /** Delivered results of Done tasks the reader hasn't opened, newest first. */
  newWork?: readonly Activity[];
  /** How many tasks New for you held at its first page; unset when `newWork` is all. */
  newWorkTotal?: number;
  filterChoices?: readonly InboxFilterChoices[];
  /** The newest visible update code, in the caller’s authorized order. */
  markThrough?: string;
  shortcutsEnabled?: boolean;
  decisions?: Readonly<Record<string, InboxRequestActions | undefined>>;
  canDecide?: (request: Request) => boolean;
  proposalNotMe?: ProposalNotMeControl;
  tab: InboxTab;
  allTab?: boolean;
  filters: FilterSelections;
  order: InboxOrder;
  selected?: InboxSelection;
  status?: InboxStatus;
  older?: OlderStatus;
  /** New for you's own pages; unset while its first page holds everything. */
  newWorkOlder?: OlderStatus;
  onLoadNewWork?: () => void;
  /** You can also decide's own pages; unset while the first read holds everything. */
  alsoDecideOlder?: OlderStatus;
  onLoadAlsoDecide?: () => void;
  failedSpaceFilter?: boolean;
  firstRun?: boolean;
  offline?: boolean;
  remoteOutcome?: string;
  errors?: Readonly<Record<string, string | undefined>>;
  /** A phone row's shorter words for a refusal the opened card says whole. */
  shortErrors?: Readonly<Record<string, string | undefined>>;
  unavailable?: Readonly<Record<string, Receipt | undefined>>;
  receiptTrails?: Readonly<Record<string, Receipt["trail"]>>;
  notes?: Readonly<Record<string, string | undefined>>;
  takenBack?: string | ReadonlySet<string>;
  /** Why a row's answer, its Undo or its Undo of Not me is cut off. */
  heldNotes?: Readonly<Record<string, WriteOutcome | undefined>>;
  /** Requests where a reply was lost: their written words may be recorded. */
  lostReplies?: ReadonlySet<string>;
  canReadSpace?: (space: { id: string }) => boolean;
  alsoDecide?: readonly Request[];
  chatHints?: Readonly<Record<string, string | undefined>>;
  management?: Readonly<
    Record<
      string,
      { transfer?: RequestTransfer; canAcknowledge?: boolean } | undefined
    >
  >;
  focusRetry?: { id: string; run: () => void; detail?: string };
  writeRetries?: readonly InboxWriteRetry[];
  /** Why the list on screen is an earlier read. */
  readError?: string;
  receipt?: InboxWriteReceipt;
  /** Set once the open question stops accepting answers while on screen. */
  closed?: ClosedQuestion & { id: string };
  onCloseClosed?: (id: string) => void;
  onLeaveLinkedClosed?: () => void;
  recordDialog?: { id: string; content: ReactNode };
  detailNavigation?: { id: string; value: RouteNavigation };
  history?: Readonly<Record<string, readonly Activity[] | undefined>>;
  editor?: { id: string; key: string; ready?: object };
  answerDays?: readonly string[];
  initiallyOpen?: boolean;
  initiallyResolved?: boolean;
  initiallyAlsoDecide?: boolean;
  initialDecisionForm?: number;
  initialKnowledgeDecline?: boolean;
  initialWriteAnswer?: boolean;
  initiallyManage?: ManagementMode;
  initiallyMenu?: boolean;
  initiallyShowEffects?: boolean;
  scrollTo?: "older" | "resolved" | "also";
  destinationStatus?: string;
  onTabChange: (tab: InboxTab) => void;
  onFiltersChange: (filters: FilterSelections) => void;
  onOrderChange: (order: InboxOrder) => void;
  /** Clears filters, unread and order in one state transition. */
  onReset?: () => void;
  onSelect: (selection: InboxSelection) => void;
  onDecision: (
    subject: InboxRequestSubject,
    binding: InboxDecisionBinding,
    answer: string,
    details?: DecisionDetails,
  ) =>
    | InboxDecisionResult
    | true
    | undefined
    | Promise<InboxDecisionResult | true | undefined>;
  onUndo: (
    subject: InboxRequestSubject,
    binding: InboxDecisionBinding,
  ) => boolean | undefined | Promise<boolean> | Promise<void>;
  onTakeBack?: (
    subject: InboxSubject,
    binding: InboxDecisionBinding,
  ) => void | Promise<void>;
  onUndoTakeBack?: (
    subject: InboxSubject,
    binding: InboxDecisionBinding,
  ) => void | Promise<void>;
  /** Takes back a change the reader wrote, before anyone decides it. */
  onWithdrawChange?: (change: KnowledgeReview) => Promise<GoalDecisionResult>;
  onLeaveOutcome: (id: string) => void;
  onReadChange: (subject: InboxSubject, read: boolean) => void | Promise<void>;
  onMarkAllRead: (through: InboxSubject) => void | Promise<void>;
  onLoadOlder?: () => void;
  onLoadNextWaiting?: () => Promise<string | null | undefined>;
  onRetry: (target: "list" | "space" | "connection") => void;
  onTransfer?: (
    subject: InboxRequestSubject,
    person: string,
    reason: string,
  ) => void | Promise<void>;
  onAnswerLater?: (
    subject: InboxRequestSubject,
    day: string,
  ) => void | Promise<void>;
}

export type InboxSubject = {
  namespaceId: string;
  id: string;
  spaceId?: string;
};
export type InboxRequestSubject = InboxSubject & { targetId: string };

/** An operation and the version authorized for the exact decision being shown. */
export type InboxDecisionBinding = {
  operation: string;
  version: string | number;
  targetId?: string;
  label?: string;
  accessibleName?: string;
};

export type InboxRequestActions = {
  inline?: Readonly<Record<string, InboxDecisionBinding | undefined>>;
  changes?: Readonly<
    Record<
      string,
      | { approve?: InboxDecisionBinding; decline?: InboxDecisionBinding }
      | undefined
    >
  >;
  approveRemaining?: InboxDecisionBinding;
  approveBlocked?: string;
  undo?: InboxDecisionBinding;
};

export type InboxDecisionResult = {
  outcome: Outcome;
  held?: HeldPick;
  undo?: InboxDecisionBinding;
};

export function requestSubject(
  namespaceId: string,
  request: Request,
  binding?: InboxDecisionBinding,
): InboxRequestSubject {
  return {
    namespaceId,
    id: request.id,
    spaceId: request.target.spaceId || undefined,
    targetId: binding?.targetId ?? request.id,
  };
}

export const countLabel = (t: Translate, fmt: Formats, count: number) =>
  count > 99
    ? t("web.catchUp.inbox.countOverflow", { count: 99 })
    : fmt.number(count);

export function requestWaits(
  request: Request,
  outcomes: InboxViewProps["outcomes"],
  heldPicks: InboxViewProps["heldPicks"],
): boolean {
  return (
    (!outcomes[request.id] || !!heldPicks[request.id]) &&
    (!request.fold ||
      request.fold.some((child) => requestWaits(child, outcomes, heldPicks)))
  );
}

export function requestWords(
  t: Translate,
  request: Request,
  viewed = 0,
  phone = false,
) {
  if (
    request.fold ||
    request.person ||
    request.ownAgentApproval ||
    (request.composed && !request.changes) ||
    (phone && request.changes)
  )
    return request.question;
  if (request.changes)
    return t("web.catchUp.inbox.changesViewed", {
      count: request.changes.length,
      viewed,
    });
  return request.question;
}

export const verbMessageKeys = {
  Answered: "web.catchUp.inbox.verbAnswered",
  Approved: "web.catchUp.inbox.verbApproved",
  Declined: "web.catchUp.inbox.verbDeclined",
  Dropped: "web.catchUp.inbox.verbDropped",
  Accepted: "web.catchUp.inbox.verbAccepted",
  "Changes requested": "web.catchUp.inbox.verbChangesRequested",
  Dismissed: "web.catchUp.inbox.verbDismissed",
  Confirmed: "web.catchUp.inbox.verbConfirmed",
  "Not yet": "web.catchUp.inbox.verbNotYet",
  Provided: "web.catchUp.inbox.verbProvided",
  Acknowledged: "web.catchUp.inbox.verbAcknowledged",
  "Handed off": "web.catchUp.inbox.verbHandedOff",
  Reassigned: "web.catchUp.inbox.verbReassigned",
  Resolved: "web.catchUp.inbox.verbResolved",
  Recorded: "web.catchUp.inbox.verbRecorded",
  "Taken back": "web.catchUp.inbox.verbTakenBack",
  Withdrawn: "web.catchUp.inbox.verbWithdrawn",
  "Out of date": "web.catchUp.inbox.requestOutOfDate",
} as const;

export function verbLabel(t: Translate, verb: string) {
  return Object.hasOwn(verbMessageKeys, verb)
    ? t(verbMessageKeys[verb as keyof typeof verbMessageKeys])
    : verb;
}

export function verbSelectKey(verb: string) {
  switch (verb) {
    case "Changes requested":
      return "Changes_requested";
    case "Not yet":
      return "Not_yet";
    case "Handed off":
      return "Handed_off";
    case "Taken back":
      return "Taken_back";
    default:
      return verb;
  }
}

export function kindSelectKey(kind: string) {
  return kind === "Goal decision" ? "Goal_decision" : kind;
}

export function taskVerdict(
  t: Translate,
  verdict: { version?: number; verb: string; actor?: string; text: string },
) {
  const { version, verb, actor, text } = verdict;
  if (version === undefined) return;
  if (verb === "Declined") {
    return {
      decision: t("web.catchUp.inbox.declinedResultVersion", {
        actor: actor ? `\u2068${actor}\u2069` : "missing",
        version,
      }),
      reason: text,
    };
  }
  if (text && (verb === "Accepted" || verb === "Changes requested"))
    return { decision: text };
}

export function quietOutcome(t: Translate, outcome: Outcome) {
  return (
    outcome.rich ??
    outcome.message ??
    t("web.catchUp.inbox.quietOutcome", {
      verb: verbLabel(t, outcome.verb),
      answer: outcome.answer,
      channel: outcome.channel ?? t("web.catchUp.inbox.onTheWeb"),
    })
  );
}

export function isTakenBack(
  takenBack: InboxViewProps["takenBack"],
  id: string,
) {
  return typeof takenBack === "string"
    ? takenBack === id
    : Boolean(takenBack?.has(id));
}

export function lowerInitial(words: string) {
  return /^\p{Lu}\p{Lu}/u.test(words)
    ? words
    : words.charAt(0).toLowerCase() + words.slice(1);
}

export const kindMessageKeys = {
  Result: "web.catchUp.inbox.kindResult",
  Task: "web.catchUp.inbox.kindTask",
  Goal: "web.catchUp.inbox.kindGoal",
  Space: "web.catchUp.inbox.kindSpace",
  Org: "web.catchUp.inbox.kindOrg",
  Knowledge: "web.catchUp.inbox.kindKnowledge",
  Security: "web.catchUp.inbox.kindSecurity",
  Comment: "web.catchUp.inbox.kindComment",
  Question: "web.catchUp.inbox.kindQuestion",
  Approval: "web.catchUp.inbox.kindApproval",
  Review: "web.catchUp.inbox.kindReview",
  "Goal decision": "web.catchUp.inbox.kindGoalDecision",
} as const;

export function kindLabel(t: Translate, kind: string) {
  return Object.hasOwn(kindMessageKeys, kind)
    ? t(kindMessageKeys[kind as keyof typeof kindMessageKeys])
    : kind;
}
