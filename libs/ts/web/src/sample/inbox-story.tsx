import { sampleProposalNotMe } from "./proposal-decisions";
import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import type { WebMessageKey } from "../../messages";
import { FrameWebBase } from "../shell/app-frame";
import type { NotificationGroup } from "../slots";
import { sampleCounts, sampleNavigation } from "./frame";
import { routePath } from "../routes";
import { isReleased } from "../capabilities";
import {
  routeIsVisible,
  type RouteNavigation,
} from "../shell/route-navigation";
import {
  SpaceStoryLinks,
  useSpaceStoryNavigation,
  useSpaceStorySession,
  writeSpaceAnswer,
  SpaceStoryDestination,
  type SignedInStoryReader,
} from "./space-story-route";
import { useSampleMe } from "./me-navigation";
import {
  requestActivity,
  type Activity,
} from "../views/catch-up/notifications/inbox/activity";
import type { RequestTransfer } from "../views/spaces/requests/hand-off/hand-off-view";
import {
  requestWaits,
  type InboxFrameOptions,
  type InboxOrder,
  type InboxSelection,
  type InboxStatus,
  type InboxSubject,
  type InboxTab,
  type InboxViewProps,
  type OlderStatus,
} from "../views/catch-up/notifications/inbox/inbox-model";
import { InboxView } from "../views/catch-up/notifications/inbox/inbox-view";
import type {
  HeldPick,
  Outcome,
  Receipt as RequestReceipt,
  Request,
  Settled,
} from "../views/spaces/requests/request";
import { GoalConfirmationView } from "../views/spaces/requests/waiting-on-you/goal-confirmation-view";
import { goalOutcome } from "../views/spaces/requests/goal-outcome";
import { englishTranslator } from "./translator";
import {
  PeoplePanel,
  type PeopleMode,
} from "../views/spaces/requests/waiting-on-people/waiting-on-people-view";
import {
  settingsCompactViewport,
  type SettingsFrameData,
} from "../shell/settings-frame";
import { useMedia } from "@lorebay/ui/goal-live-road";
import {
  followSampleLink,
  intersectSampleRouteScope,
  packageRouteAddress,
  SampleFrameReplaced,
  SampleRouteScope,
  sampleRouteAddress,
} from "./sample-destination";
import {
  mountedStoryFrame,
  SampleAppFrame,
  withStorySearch,
} from "./frame-search";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import { PageHeader } from "@lorebay/ui/page-header";
import { world } from "@lorebay/ui/story-data";
import {
  useContext,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type MouseEvent,
  type ReactNode,
  type Ref,
} from "react";
import { sharedFrame } from "./frame";
import {
  sampleRequestChatHint,
  sampleRequestConnections,
} from "./request-chat";
import {
  assignmentWords,
  eligibleRequestRecipients,
  type RequestAssignment,
} from "./request-assignment";
import { rosterFixtures } from "./space-members";
import { reviewRequests } from "./review-evidence";
import { PersonalNamespaceStory } from "./personal-first-space-story";
import {
  accessLost,
  activityTime,
  alsoRequest,
  askedByYou,
  decisionActions,
  decisionVerb,
  decisionStory,
  inboxPreset,
  ownAgentApproval,
  ownAgentApprove,
  ownAgentOutcome,
  ownAgentRequest,
  ownAgentViewer,
  requests,
  resolvedActivity,
  serverUpdates,
  spaceHref,
  spaceNames,
  stateRequests,
  stateResolved,
  updates,
  updateKinds,
  waitingOnPeople,
  type OwnAgentCase,
  type OwnAgentState,
} from "./inbox";
import { inboxStoryIdentity } from "./inbox-identity";

import type { InboxStoryState } from "./inbox";
import {
  ownAgentApprovalSettled,
  type OwnAgentApproval,
} from "../views/spaces/requests/own-agent-approval/model";

function InboxPeoplePanel(props: ComponentProps<typeof PeoplePanel>) {
  const replaced = useContext(SampleFrameReplaced);
  return replaced ? null : <PeoplePanel {...props} />;
}

export type Scenario = {
  proposalOutcome?: Outcome;
  state: InboxStoryState;

  phone?: boolean;
  /** Replaces the subjects of the named updates. */
  subjects?: Readonly<Record<string, string>>;
  /** Replaces parts of the state's own request, such as the review it carries. */
  request?: Partial<Request>;
  /** Opens the goal confirmation over the state's own request. */
  confirmation?: Pick<
    ComponentProps<typeof GoalConfirmationView>,
    "preview" | "error" | "handoff"
  >;
  allTab?: InboxViewProps["allTab"];
  /** Rows the page projected from server answers, listed with the state's own. */
  served?: readonly Activity[];
  /** New for you, above what waits. */
  newWork?: readonly Activity[];
  startOffline?: boolean;
  refuseFirstApproval?: boolean;
  alsoQuestion?: boolean;
  initialRequest?: string;
  inboxBanner?: ReactNode;
  emptyCard?: ReactNode;
  notificationGroups?: NotificationGroup | null;
  readerId?: string;
  onMarkThrough?: (subject: InboxSubject) => void;
  onDecisionAttempt?: (
    ...input: Parameters<InboxViewProps["onDecision"]>
  ) => void;
  onRoutedNavigate?: (href: string, returnToRequest?: string) => void;
  /** Withdraws the state's own request, as its asker would while the reader looks. */
  withdraw?: Ref<() => void>;
  /** The section of Waiting on people that starts open. */
  expandedPeople?: string;
  linkedFrame?: Pick<
    InboxFrameOptions,
    | "viewer"
    | "spaces"
    | "spaceId"
    | "section"
    | "searchGroups"
    | "namespace"
    | "accountLinks"
    | "appearance"
  > &
    Pick<SettingsFrameData, "settingsNamespace"> &
    Pick<RouteNavigation, "released" | "restrictedTo"> & {
      counts: typeof sharedFrame.counts;
      signedIn?: SignedInStoryReader;
    };
  linkedQueue?: Pick<
    InboxViewProps,
    | "requests"
    | "outcomes"
    | "heldPicks"
    | "canDecide"
    | "onDecision"
    | "onUndo"
    | "singleKeyShortcuts"
    | "onSingleKeyShortcutsChange"
  > & {
    addressedActivity?: Activity;
    assignmentHistory?: readonly Activity[];
    assignments?: Readonly<
      Partial<
        Record<
          string,
          {
            transfer?: RequestTransfer;
            canAcknowledge: boolean;
            note?: string;
          }
        >
      >
    >;
    chatHint: (request: Request) => string | undefined;
    spaceId?: string;
    onTransfer?: InboxViewProps["onTransfer"];
  };
};

const holdTime = 10_000;
const answerDays = ["Wed, Nov 25", "Thu, Nov 26", "Fri, Nov 27", "Mon, Nov 30"];
type InboxSampleRequest = Request & {
  assignment?: RequestAssignment;
};

function recipientOf(request: Request) {
  return request.assignedTo ?? world.me.name;
}

function readerQueue(
  request: InboxSampleRequest,
  reader: string,
): InboxSampleRequest[] {
  if (!request.fold) return recipientOf(request) === reader ? [request] : [];
  const fold = request.fold.filter((child) => recipientOf(child) === reader);
  return fold.length === request.fold.length
    ? [request]
    : fold.length
      ? [
          {
            ...request,
            fold,
            question: `${String(fold.length)} ${fold.length === 1 ? "question" : "questions"}`,
          },
        ]
      : [];
}

function withAssignment(
  requests: readonly InboxSampleRequest[],
  id: string,
  assignment: RequestAssignment,
): readonly InboxSampleRequest[] {
  return requests.map((request) => {
    if (request.id === id && recipientOf(request) === assignment.from)
      return { ...request, assignedTo: assignment.to, assignment };
    if (request.fold?.some((child) => child.id === id))
      return { ...request, fold: withAssignment(request.fold, id, assignment) };
    return request;
  });
}
const knowledgeChanged = "Proposal changed since you opened it.";
const approvalChanged =
  "Tide changed the amount from $1,240 to $1,310. Decide again.";
const spaces = Object.fromEntries(
  Object.entries(spaceNames).map(([id, name]) => [
    id,
    { name, href: spaceHref(id) },
  ]),
);
function filtersFor(state: InboxStoryState): FilterSelections {
  if (state === "filtered")
    return { space: ["crew"], kind: ["Question"], agent: ["Quill"] };
  if (state === "no-results")
    return { space: ["research"], kind: ["Approval"] };
  if (state === "all-filtered")
    return { space: ["crew"], kind: ["Results and tasks"], agent: ["Harbor"] };
  return {};
}

function matches(filters: FilterSelections, key: string, value = "") {
  return !filters[key]?.length || filters[key].includes(value);
}

function queueMatches(filters: FilterSelections, request: Request) {
  return (
    matches(filters, "space", request.target.spaceId) &&
    matches(filters, "kind", request.kind) &&
    matches(filters, "agent", request.asker)
  );
}

function activityMatches(
  filters: FilterSelections,
  activity: Activity,
  unread: ReadonlySet<string>,
) {
  return (
    matches(filters, "space", activity.space) &&
    matches(filters, "kind", activity.group) &&
    matches(filters, "agent", activity.by) &&
    (!filters.unread?.length || unread.has(activity.id))
  );
}

function rankRequest(a: Request, b: Request, order: InboxOrder) {
  return (
    Number(Boolean(b.blocking)) - Number(Boolean(a.blocking)) ||
    (order === "space"
      ? a.target.spaceId.localeCompare(b.target.spaceId)
      : 0) ||
    (order === "kind" ? a.kind.localeCompare(b.kind) : 0) ||
    (order === "oldest" ? 0 : (a.due ?? Infinity) - (b.due ?? Infinity)) ||
    b.minutes - a.minutes
  );
}

const requestVerbs = {
  Question: "answer",
  Approval: "approve",
  Review: "review",
  "Goal decision": "decide",
} as const;

const pick: Outcome = { verb: "Answered", answer: "Use the Rule as written" };
const elsewhere: Outcome = {
  ...pick,
  actor: "Priya Nair",
  channel: "In chat at 10:24 AM",
  message: "Priya answered in chat at 10:24 AM",
};

const cutOffNotes: Partial<
  Record<
    InboxStoryState,
    { kind: WriteOutcome["kind"]; key: WebMessageKey; reload?: boolean }
  >
> = {
  "undo-offline": {
    kind: "pending",
    key: "web.requests.heldAnswer.askOffline",
  },
  "decision-not-received": {
    kind: "refused",
    key: "web.requests.heldAnswer.notReceived",
  },
  "decision-refused": {
    kind: "refused",
    key: "web.requests.heldAnswer.refusedFallback",
  },
  "decision-unverifiable": {
    kind: "unknown",
    key: "web.requests.heldAnswer.unverifiable",
    reload: true,
  },
  "answer-unknown": {
    kind: "pending",
    key: "web.requests.heldAnswer.asking",
  },
};

function initialOutcomes(
  state: InboxStoryState,
): Readonly<Record<string, Outcome>> {
  if (state === "held" || state === "offline" || state === "undo-offline")
    return { "R-31": pick };
  if (state === "resolved-elsewhere")
    return { "R-31": { ...elsewhere, byReader: false, when: "November 25" } };
  if (state === "lost")
    return {
      "R-31": {
        ...elsewhere,
        message: "Already answered by Priya in chat at 10:24 AM",
      },
    };
  return {};
}

function sourceUpdates(state: InboxStoryState) {
  if (["all-empty", "first-run", "no-access"].includes(state)) return [];
  if (state === "all-server") return serverUpdates;
  if (state === "lost-space")
    return [
      accessLost,
      ...updates.filter(
        ({ space, earlier }) => space !== "research" && !earlier,
      ),
    ];
  return updates.filter(({ earlier }) => !earlier);
}

export function InboxStory({
  state,

  phone: phoneStory,
  request: replacement,
  subjects,
  confirmation,
  allTab,
  served = [],
  newWork = [],
  startOffline,
  refuseFirstApproval,
  alsoQuestion,
  initialRequest,
  inboxBanner,
  emptyCard,
  notificationGroups,
  onMarkThrough,
  onDecisionAttempt,
  linkedFrame,
  linkedQueue,
  onRoutedNavigate,
  proposalOutcome,
  withdraw,
  expandedPeople,
}: Scenario) {
  const webBase = useContext(FrameWebBase);
  const routeScope = intersectSampleRouteScope(
    useContext(SampleRouteScope),
    linkedFrame,
  );
  const reader = linkedFrame?.viewer.name ?? world.me.name;
  const addressed = linkedQueue?.addressedActivity;
  const assignmentHistory = linkedQueue?.assignmentHistory ?? [];
  const addressedRecord =
    addressed ?? assignmentHistory.find(({ id }) => id === initialRequest);
  const openAll = !!addressedRecord && initialRequest === addressedRecord.id;
  const personal = linkedFrame?.namespace.href === "/" + world.me.personal;
  const fixtureHistory =
    !personal && (!linkedQueue || reader === world.me.name || !initialRequest);
  const demo = decisionStory(state);
  const baseState = demo?.base ?? state;
  const preset = inboxPreset(baseState);
  const [narrow, setNarrow] = useState(
    () => matchMedia("(width <= 699px)").matches,
  );
  const phone = phoneStory || narrow;
  const [storyShortcuts, setStoryShortcuts] = useState(
    state !== "shortcuts-off",
  );
  const singleKeyShortcuts = linkedQueue?.singleKeyShortcuts ?? storyShortcuts;
  const onSingleKeyShortcutsChange =
    linkedQueue?.onSingleKeyShortcutsChange ?? setStoryShortcuts;
  const [tab, setTab] = useState<InboxTab>(
    preset.all || openAll ? "all" : "waiting",
  );
  const isRelayedState = state === "relayed" || state === "relayed-empty";
  const [resolvedFilter, setResolvedFilter] = useState<"recent" | "relayed">(
    isRelayedState ? "relayed" : "recent",
  );
  const [selected, setSelected] = useState<InboxSelection>({
    id:
      initialRequest ??
      (state === "relayed"
        ? "relayed-answer-lark"
        : state === "relayed-empty"
          ? ""
          : preset.all
            ? preset.receipt || (state === "lost-space" ? accessLost.id : "")
            : preset.receipt || preset.target),
    section:
      preset.all || openAll
        ? "all"
        : isRelayedState || preset.receipt || proposalOutcome
          ? "resolved"
          : "queue",
  });
  const [filters, setFilters] = useState(() => filtersFor(state));
  const [closed, setClosed] = useState<{ row: string; message: string }>();
  const [order, setOrder] = useState<InboxOrder>("default");
  const [storySource, setSource] = useState<readonly InboxSampleRequest[]>(() =>
    stateRequests(baseState, state === "worst-case", true).map((request) => {
      if (request.id !== preset.target) return request;
      const selected = { ...request, ...replacement };
      if (!demo?.agentGone) return selected;
      const review = reviewRequests.noChecks.review;
      return {
        ...selected,
        review: {
          ...review,
          task: {
            ...review.task,
            agent_active: false,
            sponsor_can_rework: false,
          },
        },
      };
    }),
  );
  const [confirming, setConfirming] = useState(!!confirmation);
  useImperativeHandle(
    withdraw,
    () => () => {
      setSource((all) => all.filter(({ id }) => id !== preset.target));
      setClosed({
        row: preset.target,
        message: "This request is no longer open.",
      });
    },
    [preset.target],
  );
  const source =
    linkedQueue?.requests ??
    storySource.flatMap((request) => readerQueue(request, reader));
  const [storyOutcomes, setOutcomes] = useState(() =>
    proposalOutcome
      ? { [preset.target]: proposalOutcome }
      : demo?.outcome
        ? { [preset.target]: demo.outcome }
        : initialOutcomes(state),
  );
  const [settled, setSettled] = useState<Readonly<Record<string, Settled>>>(
    () => (demo?.settled ? { [preset.target]: demo.settled } : {}),
  );

  const [retained, setRetained] = useState<
    Readonly<
      Record<
        string,
        (HeldPick & { pickedOptionId?: string; refusal?: string }) | undefined
      >
    >
  >(() => {
    if (demo?.outcome)
      return { [preset.target]: { until: Date.now() + holdTime } };
    if (state === "held" || state === "offline" || state === "undo-offline")
      return {
        "R-31": { until: Date.now() + holdTime, pickedOptionId: "opt-1" },
      };
    return {};
  });
  const outcomes = linkedQueue?.outcomes ?? storyOutcomes;
  const recentOutcomes = new Set(
    Object.entries(linkedQueue?.heldPicks ?? retained).flatMap(([id, entry]) =>
      entry ? [id] : [],
    ),
  );
  const held =
    linkedQueue?.heldPicks ??
    Object.fromEntries(
      Object.entries(retained).filter(
        ([, entry]) => entry?.pickedOptionId !== undefined,
      ),
    );
  const [remote, setRemote] = useState(
    state === "lost" || state === "resolved-elsewhere"
      ? preset.target
      : undefined,
  );
  const [older, setOlder] = useState<OlderStatus>(
    state === "older-loading"
      ? "loading"
      : state === "older-error"
        ? "error"
        : emptyCard ||
            state === "empty" ||
            state === "empty-resolved" ||
            state === "first-run" ||
            state === "one-question" ||
            state === "two-questions"
          ? "done"
          : "idle",
  );
  const [status, setStatus] = useState<InboxStatus>(
    state === "loading" || state === "list-error" || state === "no-access"
      ? state
      : "ready",
  );
  const [unread, setUnread] = useState<ReadonlySet<string>>(
    () =>
      new Set(
        state === "all-read" || !fixtureHistory
          ? []
          : [
              ...sourceUpdates(state)
                .filter(({ unread }) => unread)
                .map(({ id }) => id),
              ...stateResolved(state).flatMap(({ request, updateId }) =>
                updateId ? [request.id] : [],
              ),
            ],
      ),
  );
  const t = useTranslations();
  const cutOff = cutOffNotes[state];
  const [offline, setOffline] = useState(state === "offline" || !!startOffline);
  const [willRefuseApproval, setWillRefuseApproval] =
    useState(!!refuseFirstApproval);
  const [spaceError, setSpaceError] = useState(state === "filter-error");
  const [takenBack, setTakenBack] = useState(
    state === "taken-back" ? preset.receipt : undefined,
  );
  const [peopleGroup, setPeopleGroup] = useState("Person");
  const [peopleFilters, setPeopleFilters] = useState<FilterSelections>({});
  const [peopleMode, setPeopleMode] = useState<PeopleMode | undefined>(
    state === "asked-by-you" || state === "waiting-on-people"
      ? state
      : state === "asked-by-you-empty"
        ? "asked-by-you"
        : state === "waiting-on-people-empty"
          ? "waiting-on-people"
          : undefined,
  );
  const [errors, setErrors] = useState<Readonly<Record<string, string>>>(
    state === "refused"
      ? {
          [preset.target]: approvalChanged,
        }
      : state === "knowledge-change-refused"
        ? {
            [preset.target]: knowledgeChanged,
          }
        : state === "pick-error"
          ? {
              [preset.target]:
                "“Use the Rule as written” wasn’t recorded. Pick again.",
            }
          : {},
  );
  const [notes, setNotes] = useState<Readonly<Record<string, string>>>({});
  const [destination, setDestination] = useState<string>();
  const [recordHref, openRecord] = useSpaceStoryNavigation();
  const [recordOpening, setRecordOpening] = useState<typeof routeScope>();
  const recordScope = intersectSampleRouteScope(routeScope, recordOpening);
  const retainedRecord =
    !onRoutedNavigate &&
    recordHref &&
    packageRouteAddress(recordHref, recordScope);
  function openDirectRecord(href?: string) {
    if (
      href &&
      !packageRouteAddress(href, retainedRecord ? recordScope : routeScope)
    )
      return;
    if (!href || !retainedRecord)
      setRecordOpening(href ? routeScope : undefined);
    openRecord(href);
  }
  const recordSession = useSpaceStorySession(
    [],
    baseState === "goal-achieved" ? baseState : undefined,
  );
  const navigate = (href: string) => {
    if (onRoutedNavigate && href.startsWith("/")) {
      const request =
        source.find(({ id }) => id === selected.id) ??
        (addressedRecord?.id === selected.id
          ? addressedRecord.request
          : undefined);
      const target = request?.target.href;
      onRoutedNavigate(
        href,
        target &&
          new URL(href, location.origin).pathname ===
            new URL(target, location.origin).pathname
          ? request.id
          : undefined,
      );
      return;
    }
    if (
      href.replace(/\?namespace=[^&#]*$/u, "") === routePath("inbox") &&
      status === "no-access"
    ) {
      setSource(stateRequests("default", false, true));
      setStatus("ready");
    }
    setDestination(href);
  };

  useEffect(() => {
    const size = matchMedia("(width <= 699px)");
    const change = (event: MediaQueryListEvent) => {
      setNarrow(event.matches);
    };
    size.addEventListener("change", change);
    return () => {
      size.removeEventListener("change", change);
    };
  }, []);

  useEffect(() => {
    // A cut-off card stays as pictured; its hold never runs out.
    if (offline || cutOff) return;
    const next = Math.min(
      ...Object.values(retained).flatMap((entry) =>
        entry ? [entry.until] : [],
      ),
    );
    if (!Number.isFinite(next)) return;
    const timer = window.setTimeout(
      () => {
        const now = Date.now();
        const refusals = Object.entries(retained).flatMap(([id, entry]) =>
          entry?.refusal && entry.until <= now
            ? [[id, entry.refusal] as const]
            : [],
        );
        if (refusals.length) {
          setOutcomes((previous) =>
            Object.fromEntries(
              Object.entries(previous).filter(
                ([id]) => !refusals.some(([refused]) => refused === id),
              ),
            ),
          );
          setErrors((previous) => ({
            ...previous,
            ...Object.fromEntries(refusals),
          }));
          setSource((previous) =>
            previous.map((request) =>
              refusals.some(([id]) => id === request.id)
                ? {
                    ...request,
                    approval: request.approval && {
                      ...request.approval,
                      values: request.approval.values.map((row) =>
                        row.name === "Amount"
                          ? { ...row, value: "$1,310" }
                          : row,
                      ),
                    },
                  }
                : request,
            ),
          );
        }
        setRetained((previous) =>
          Object.fromEntries(
            Object.entries(previous).filter(
              ([, entry]) => entry && entry.until > now,
            ),
          ),
        );
      },
      Math.max(0, next - Date.now()),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [retained, offline, cutOff]);

  useEffect(() => {
    if (status !== "loading") return;
    const timer = window.setTimeout(
      () => {
        setStatus("ready");
      },
      state === "loading" ? 4000 : 450,
    );
    return () => {
      clearTimeout(timer);
    };
  }, [state, status]);

  useEffect(() => {
    if (older !== "loading") return;
    const timer = window.setTimeout(
      () => {
        setOlder("done");
      },
      state === "older-loading" ? 4500 : 650,
    );
    return () => {
      clearTimeout(timer);
    };
  }, [older, state]);

  useEffect(() => {
    if (!takenBack) return;
    const reopened = stateResolved(state).find(
      ({ request }) => request.id === takenBack,
    )?.request;
    const timer = window.setTimeout(() => {
      setTakenBack(undefined);
      if (reopened) setSource((previous) => [...previous, reopened]);
    }, holdTime);
    return () => {
      clearTimeout(timer);
    };
  }, [state, takenBack]);

  const also: Request = alsoQuestion
    ? { ...requests[5], id: alsoRequest.id, note: alsoRequest.note }
    : alsoRequest;
  const canonical: readonly InboxSampleRequest[] =
    linkedQueue?.requests ?? storySource;
  const visibleSpace = (space?: string) =>
    !linkedQueue?.spaceId || linkedQueue.spaceId === space;
  const actionableRequests = new Map(
    [...source, also].flatMap((record) =>
      (record.fold ?? [record]).map(
        (request) => [request.id, request] as const,
      ),
    ),
  );
  const allRequests: readonly InboxSampleRequest[] = [
    ...canonical,
    ...canonical.flatMap(({ fold }) => fold ?? []),
    ...(fixtureHistory
      ? stateResolved(state).flatMap(({ request }) =>
          visibleSpace(request.target.spaceId) ? [request] : [],
        )
      : []),
    ...(addressedRecord?.request ? [addressedRecord.request] : []),
    ...assignmentHistory.flatMap(({ request, id }) =>
      request && addressedRecord?.id !== id ? [request] : [],
    ),
    also,
  ];
  const { actors, provenance } = inboxStoryIdentity(
    allRequests,
    reader,
    (request) =>
      request.assignment
        ? assignmentWords(request.assignment)
        : linkedQueue?.assignments?.[request.id]?.note,
  );
  const unavailable: Record<string, RequestReceipt> = {};
  const management: Record<
    string,
    NonNullable<InboxViewProps["management"]>[string]
  > = {};
  const chatHints: Record<string, string | undefined> = {};
  const standaloneRosters = new Map<
    string,
    ReturnType<typeof rosterFixtures>
  >();
  for (const request of allRequests) {
    if (state === "read-only" && request.target.spaceId === "crew") {
      unavailable[request.id] = {
        words: "Can’t be answered while Crew is read-only",
        when: request.age,
      };
    }
    const recipient = recipientOf(request);
    const space = request.target.spaceId;
    const open =
      request.id !== also.id &&
      !outcomes[request.id] &&
      !held[request.id] &&
      remote !== request.id &&
      !offline &&
      !unavailable[request.id];
    if (open)
      chatHints[request.id] = linkedQueue
        ? linkedQueue.chatHint(request)
        : sampleRequestChatHint({
            request,
            recipientId: request.assignedToId ?? "elena",
            readerId: linkedFrame?.signedIn?.access.id ?? "elena",
            askerId: request.askerId,
            connections: sampleRequestConnections(space),
          });
    if (personal || !open) continue;
    const linked = linkedQueue?.assignments?.[request.id];
    if (linkedQueue) {
      if (linked) management[request.id] = linked;
      continue;
    }
    const own = recipient === reader;
    if (own && !standaloneRosters.has(space))
      standaloneRosters.set(space, rosterFixtures(state, space));
    const roster = standaloneRosters.get(space);
    if (
      own &&
      roster?.some(
        ({ name, left, role }) => name === reader && !left && role !== "Viewer",
      )
    ) {
      const candidates = eligibleRequestRecipients(
        request,
        roster,
        recipient,
      ).map(({ name }) => name);
      management[request.id] = {
        canAcknowledge: true,
        transfer:
          candidates.length > 0
            ? { intent: "hand-off", eligible: candidates }
            : undefined,
      };
    }
  }
  const resolved = [
    ...(fixtureHistory ? resolvedActivity(stateResolved(state)) : []).filter(
      (record) =>
        visibleSpace(record.space) &&
        !source.some(({ id }) => id === record.id),
    ),
    ...allRequests.flatMap((request) => {
      const outcome = outcomes[request.id];
      return outcome &&
        !held[request.id] &&
        (linkedQueue || recipientOf(request) === reader)
        ? [requestActivity(request, outcome)]
        : [];
    }),
  ];
  const lark = world.agents.find(({ id }) => id === "lark") ?? world.agents[0];
  const scoutAgent =
    world.agents.find(({ id }) => id === "scout") ?? world.agents[0];
  const quill =
    world.agents.find(({ id }) => id === "quill") ?? world.agents[0];
  const sampleRelayed: Activity[] =
    state === "relayed-empty"
      ? []
      : [
          ...(lark
            ? [
                {
                  id: "relayed-answer-lark",
                  actor: lark.name,
                  actorType: "agent" as const,
                  actorInitial: lark.name[0],
                  by: lark.name,
                  text: "Yes, include the Crew FAQ.",
                  title: "Yes, include the Crew FAQ.",
                  object: "Launch email schedule",
                  note: `in chat, relayed by ${lark.name}`,
                  kind: "Question" as const,
                  group: "Requests" as const,
                  space: "launch",
                  spaceName: spaceNames.launch,
                  minutes: 18,
                  state: "Include the FAQ",
                  receipt: {
                    verb: "Include the FAQ",
                    text: "",
                    closingDecision: "Include the FAQ",
                    channel: `in chat, relayed by ${lark.name}`,
                    channelCode: "chat_relay",
                    takeBack: {
                      operation: "not_me_request",
                      targetId: "01948b10-0000-7000-8000-000000000031",
                      version: "01948b10-0000-7000-8000-000000000041",
                    },
                  },
                },
              ]
            : []),
          ...(scoutAgent
            ? [
                {
                  id: "relayed-voided-scout",
                  actor: scoutAgent.name,
                  actorType: "agent" as const,
                  actorInitial: scoutAgent.name[0],
                  by: scoutAgent.name,
                  text: "Hold the release until Friday.",
                  title: "Hold the release until Friday.",
                  object: "Release checklist",
                  note: `in chat, relayed by ${scoutAgent.name}`,
                  kind: "Question" as const,
                  group: "Requests" as const,
                  space: "launch",
                  spaceName: spaceNames.launch,
                  minutes: 29,
                  state: "Taken back",
                  receipt: {
                    verb: "Taken back",
                    text: `by ${world.me.name} (Not me)`,
                    closingDecision: `Taken back by ${world.me.name} (Not me)`,
                    channel: `in chat, relayed by ${scoutAgent.name}`,
                    channelCode: "chat_relay",
                  },
                },
              ]
            : []),
          ...(quill
            ? [
                {
                  id: "relayed-knowledge-mark",
                  actor: quill.name,
                  actorType: "agent" as const,
                  actorInitial: quill.name[0],
                  by: quill.name,
                  text: "Marked launch checklist up to date.",
                  title: "Marked launch checklist up to date.",
                  object: "Launch checklist",
                  note: `in chat, relayed by ${quill.name}`,
                  kind: "Knowledge" as const,
                  group: "Requests" as const,
                  space: "handbook",
                  spaceName: spaceNames.handbook,
                  minutes: 42,
                  state: "",
                  receipt: {
                    verb: "",
                    text: "",
                    closingDecision: "",
                    channel: `in chat, relayed by ${quill.name}`,
                    channelCode: "chat_relay",
                    takeBack: {
                      operation: "not_me_knowledge",
                      targetId: "01948b10-0000-7000-8000-000000000099",
                      version: "mark-1",
                    },
                  },
                },
              ]
            : []),
        ];
  const records = (
    !fixtureHistory
      ? []
      : older === "done" && state !== "all-server"
        ? [...sourceUpdates(state), ...updates.filter(({ earlier }) => earlier)]
        : sourceUpdates(state)
  )
    .filter(({ space }) => visibleSpace(space))
    .map((record) => ({
      ...record,
      object: subjects?.[record.id] ?? record.object,
    }));
  const standaloneHistory = linkedQueue
    ? []
    : allRequests.flatMap((request) =>
        request.assignment && recipientOf(request) !== reader
          ? [
              {
                ...requestActivity(request),
                waiting: undefined,
                state: `Waiting on ${recipientOf(request)}`,
              },
            ]
          : [],
      );
  const currentSpaces = linkedFrame
    ? Object.fromEntries(
        linkedFrame.spaces.map(({ id, name, href }) => [id, { name, href }]),
      )
    : spaces;
  const sample = sharedFrame;
  const initialPanel =
    state === "space-switcher"
      ? "spaces"
      : state.startsWith("search")
        ? "search"
        : state.startsWith("shortcuts")
          ? "shortcuts"
          : undefined;
  const initialSearch =
    state === "search"
      ? "T-19"
      : state === "search-empty"
        ? "G-99"
        : state === "search-names"
          ? "launch"
          : undefined;

  function navigateMounted(href: string) {
    const target = sampleRouteAddress(webBase, href, routeScope);
    if (!target) return false;
    if (me.followPersonalLink(target.href)) return true;
    if (!onRoutedNavigate && target.id === "goal")
      openDirectRecord(target.href);
    else navigate(target.href);
    return true;
  }

  function observeLink(event: MouseEvent<HTMLDivElement>) {
    followSampleLink(event, navigateMounted, true);
  }

  function undo(id: string) {
    setRetained((previous) => ({ ...previous, [id]: undefined }));
    setOutcomes((previous) =>
      Object.fromEntries(
        Object.entries(previous).filter(([key]) => key !== id),
      ),
    );
  }

  const receipt = resolved.find(({ id }) => id === preset.receipt);
  const receiptTrails =
    state === "receipt" && receipt
      ? {
          [receipt.id]: {
            answered: activityTime(receipt.minutes).clock,
            pickedUp: activityTime(receipt.minutes - 2).clock,
            addressed: activityTime(receipt.minutes - 7).clock,
            href: receipt.href && `${receipt.href}#decision-D-6`,
          },
        }
      : undefined;
  const waiting = source.filter((request) =>
    requestWaits(request, outcomes, held),
  );
  const visibleRequests = source
    .filter((request) => queueMatches(filters, request))
    .sort((a, b) => rankRequest(a, b, order));
  const activities = [
    ...new Map(
      [
        ...source
          .filter(
            (request) =>
              requestWaits(request, outcomes, held) ||
              recentOutcomes.has(request.id),
          )
          .map((request) =>
            requestActivity(
              request,
              outcomes[request.id],
              Boolean(held[request.id]),
            ),
          ),
        ...records,
        ...served,
        ...assignmentHistory,
        ...standaloneHistory,
        ...resolved,
      ].map((item) => [item.id, item]),
    ).values(),
  ]
    .filter((item) => activityMatches(filters, item, unread))
    .sort((a, b) =>
      order === "oldest" ? b.minutes - a.minutes : a.minutes - b.minutes,
    );
  const visibleUpdates = activities.filter(
    ({ updateId }) => updateId !== undefined,
  );
  const markThrough =
    order === "oldest" ? visibleUpdates.at(-1) : visibleUpdates[0];
  const visibleUnread = new Set(
    visibleUpdates.filter(({ id }) => unread.has(id)).map(({ id }) => id),
  );
  const filterAgents = new Set(
    [
      ...source.flatMap((request) => [
        request.asker,
        ...(request.fold?.map(({ asker }) => asker) ?? []),
      ]),
      ...records.flatMap(({ by }) => (by ? [by] : [])),
    ].filter((name) => actors[name]?.type === "agent"),
  );
  const filterSpaces =
    state === "worst-case"
      ? Object.entries(currentSpaces).map(([id, { name }]) => ({ id, name }))
      : (linkedFrame?.spaces ?? sample.spaces);
  const filterChoices = [
    {
      id: "space",
      label: "Space",
      options: filterSpaces
        .filter(({ id }) => state !== "lost-space" || id !== "research")
        .map(({ id, name }) => ({ value: id, label: name })),
    },
    {
      id: "kind",
      label: "Kind",
      options: (tab === "all" ? updateKinds : Object.keys(requestVerbs)).map(
        (value) => ({
          value,
          label:
            tab === "all" &&
            value.toLowerCase().replaceAll(" ", "_") ===
              notificationGroups?.choice
              ? notificationGroups.label
              : value,
        }),
      ),
    },
    {
      id: "agent",
      label: "Agent",
      options: [...filterAgents]
        .sort()
        .map((value) => ({ value, label: value })),
    },
    ...(tab === "all"
      ? [
          {
            id: "unread",
            label: "Read status",
            options: [{ value: "yes", label: "Unread only" }],
          },
        ]
      : []),
  ];
  const frame = {
    ...routeScope,
    rail: sample.rail,
    namespace: linkedFrame?.namespace ?? sample.namespace,
    viewer: linkedFrame?.viewer ?? sample.viewer,
    spaces: linkedFrame?.spaces ?? sample.spaces,
    spaceId: linkedFrame?.spaceId,
    section: linkedFrame?.section,
    accountLinks: linkedFrame?.accountLinks,
    settingsNamespace: linkedFrame?.settingsNamespace,
    onCreateSpace: () => {
      navigate("Create a space");
    },
    onNavigate: navigate,
    onSignOut: () => {
      navigate("Sign out");
    },
    searchGroups: linkedFrame?.searchGroups ?? sample.searchGroups,
    appearance: linkedFrame?.appearance ?? recordSession.previewAppearance,
    phoneNotificationsSummary: "Waiting on you · summary email 8:00 AM",
    initialPanel,
    initialSearch,
  } satisfies Omit<InboxFrameOptions, "onSearchSelect"> &
    Pick<SettingsFrameData, "settingsNamespace">;
  const me = useSampleMe(
    {
      ...frame,

      counts: linkedFrame?.counts ?? sampleCounts(waiting.length, frame.spaces),
    },
    {
      routed: Boolean(onRoutedNavigate),
      rawFrame: !linkedFrame,
      origin: {
        session: recordSession,
        signedIn: linkedFrame?.signedIn,
        phone,
      },
      appearanceActive: !retainedRecord && !peopleMode,
    },
  );
  if (retainedRecord)
    return (
      <SampleRouteScope.Provider value={recordScope}>
        <SpaceStoryDestination
          href={retainedRecord.href}
          phone={phone}
          session={me.session}
          signedIn={me.signedIn}
          navigate={openDirectRecord}
          onBack={() => {
            openDirectRecord();
          }}
        />
      </SampleRouteScope.Provider>
    );
  if (me.page) return me.page;
  if (peopleMode) {
    const waitingOnOthers = peopleMode === "waiting-on-people";
    return (
      <div onClick={observeLink}>
        <SampleAppFrame
          {...frame}
          origin={{ session: me.session, signedIn: me.signedIn, phone }}
          onNavigate={me.navigatePackage}

          counts={sampleCounts(waiting.length, frame.spaces)}
          singleKeyShortcuts={singleKeyShortcuts}
          onSingleKeyShortcutsChange={onSingleKeyShortcutsChange}
          area={waitingOnOthers ? "spaces" : "home"}
          spaceId={waitingOnOthers ? "crew" : undefined}
          section={waitingOnOthers ? "overview" : undefined}
          breadcrumb={
            waitingOnOthers
              ? {
                  ancestors: [
                    {
                      label: spaceNames.crew ?? "Crew launch",
                      href: spaceHref("crew"),
                    },
                  ],
                  current: "Overview",
                }
              : undefined
          }
          title={waitingOnOthers ? undefined : "Home"}
        >
          <PageHeader title={waitingOnOthers ? "Overview" : "Home"} />
          <InboxPeoplePanel
            navigation={sampleNavigation(frame, me.navigateMounted)}
            mode={peopleMode}
            spaceId={waitingOnOthers ? "crew" : undefined}
            view={{
              group: peopleGroup,
              filters: peopleFilters,
              onGroup: setPeopleGroup,
              onFilters: setPeopleFilters,
            }}
            phone={phone}
            records={
              state.endsWith("-empty")
                ? []
                : waitingOnOthers
                  ? waitingOnPeople
                  : askedByYou
            }
            spaces={currentSpaces}
            actors={actors}
            readerId={world.me.personal}
            defaultExpandedGroup={expandedPeople}
            close={() => {
              setPeopleMode(undefined);
            }}
          />
        </SampleAppFrame>
      </div>
    );
  }
  return (
    <div onClick={observeLink}>
      <InboxView
        inboxBanner={inboxBanner}
        emptyCard={emptyCard}
        phone={phone}
        allTab={allTab}
        frame={mountedStoryFrame(
          withStorySearch(
            { ...me.frame, onNavigate: me.navigatePackage },
            onRoutedNavigate ? me.openRecord : openDirectRecord,
          ),
          webBase,
        )}
        singleKeyShortcuts={singleKeyShortcuts}
        onSingleKeyShortcutsChange={onSingleKeyShortcutsChange}
        requests={visibleRequests}
        outcomes={outcomes}
        proposalNotMe={sampleProposalNotMe}
        heldPicks={held}
        recentOutcomes={recentOutcomes}
        settledChanges={settled}
        addressedActivity={addressed}
        updates={activities}
        head={
          state === "resolved"
            ? { resolved: 8 }
            : resolved.length === 0
              ? { resolved: 0 }
              : undefined
        }
        resolved={resolved.filter(
          ({ request }) => !request || queueMatches(filters, request),
        )}
        resolvedFilter={resolvedFilter}
        onResolvedFilterChange={setResolvedFilter}
        relayed={sampleRelayed}
        unread={new Set([...visibleUnread, ...newWork.map(({ id }) => id)])}
        newWork={newWork}
        spaces={currentSpaces}
        actors={
          me.frame.namespace.logo
            ? {
                ...actors,
                [me.frame.namespace.name]: {
                  name: me.frame.namespace.name,
                  type: "org",
                  logo: me.frame.namespace.logo,
                },
              }
            : actors
        }
        provenance={provenance}
        readTime={activityTime}
        count={waiting.length}
        counts={{ ...me.frame.counts, newWork: newWork.length }}
        namespaceId={world.org.slug}
        navigation={sampleNavigation(me.frame, navigateMounted, !offline)}
        decisions={Object.fromEntries(
          [...actionableRequests].map(([id, request]) => [
            id,
            decisionActions(request),
          ]),
        )}
        canDecide={
          linkedQueue?.canDecide ??
          ((request) =>
            request.id === also.id || recipientOf(request) === reader)
        }
        tab={tab}
        filters={filters}
        filterChoices={filterChoices}
        markThrough={markThrough?.updateId}
        order={order}
        selected={selected}
        status={status}
        older={older}
        failedSpaceFilter={spaceError}
        firstRun={state === "first-run" || state === "all-empty"}
        offline={offline}
        remoteOutcome={remote}
        errors={errors}
        unavailable={unavailable}
        receiptTrails={receiptTrails}
        notes={notes}
        takenBack={takenBack}
        lostReplies={
          cutOff?.kind === "pending" || cutOff?.reload
            ? new Set(["R-31"])
            : undefined
        }
        heldNotes={
          cutOff && {
            "R-31": {
              kind: cutOff.kind,
              message: t(cutOff.key, { brand: t("brand") }),
              reload: cutOff.reload,
            },
          }
        }
        alsoDecide={
          !linkedQueue && source.length > 0 && queueMatches(filters, also)
            ? [also]
            : undefined
        }
        chatHints={chatHints}
        management={management}
        answerDays={answerDays}
        initiallyOpen={
          Boolean(initialRequest || cutOff || demo) ||
          preset.hasPane ||
          (!phone && state === "relayed")
        }
        recordDialog={
          confirmation && confirming
            ? {
                id: preset.target,
                content: (
                  <GoalConfirmationView
                    {...confirmation}
                    phone={phone}
                    base={webBase}
                    navigation={sampleNavigation(
                      me.frame,
                      navigateMounted,
                      !offline,
                    )}
                    spaceId="research"
                    pending={false}
                    onConfirm={() => {
                      setConfirming(false);
                    }}
                    onClose={() => {
                      setConfirming(false);
                    }}
                  />
                ),
              }
            : undefined
        }
        initialDecisionForm={demo?.reason}
        initialKnowledgeDecline={demo?.knowledgeDecline}
        initialWriteAnswer={demo?.write}
        initiallyResolved={Boolean(preset.receipt) || isRelayedState}
        initiallyAlsoDecide={state === "also-decide"}
        initiallyManage={
          state === "hand-off" || state === "answer-later" ? state : undefined
        }
        initiallyMenu={state === "request-menu"}
        initiallyShowEffects={state === "not-me-effects"}
        scrollTo={
          state.startsWith("older-")
            ? "older"
            : state === "also-decide"
              ? "also"
              : isRelayedState || (preset.receipt && !preset.all)
                ? "resolved"
                : undefined
        }
        destinationStatus={destination}
        onTabChange={(tab) => {
          setTab(tab);
          setFilters({});
          setOrder("default");
        }}
        onFiltersChange={setFilters}
        onOrderChange={setOrder}
        onSelect={setSelected}
        receipt={closed && { ...closed, refused: false, closed: true }}
        onWithdrawChange={() => {
          setClosed({
            row: selected.id,
            message: "You took this change back.",
          });
          return Promise.resolve(undefined);
        }}
        onDecision={(subject, binding, answer, details) => {
          onDecisionAttempt?.(subject, binding, answer, details);
          if (linkedQueue)
            return linkedQueue.onDecision(subject, binding, answer, details);
          const id = subject.id;
          const request = actionableRequests.get(id);
          const verb = request && decisionVerb(request, subject, binding);
          if (
            !request ||
            !verb ||
            offline ||
            unavailable[id] ||
            held[id] ||
            outcomes[id] ||
            (request.id !== also.id && recipientOf(request) !== reader)
          )
            return;
          if (request.goalAction === "confirm") {
            if (
              request.submittedVersion === undefined ||
              typeof binding.version !== "number"
            )
              return;
            const closed =
              verb === "Not yet"
                ? goalOutcome(englishTranslator, "not_yet_goal", {
                    you: true,
                    channel: "web",
                    channel_code: "web",
                    reason: details?.reason,
                  })
                : undefined;
            const result = writeSpaceAnswer(
              recordSession,
              request,
              "default",
              undefined,
              {
                verb,
                answer,
                message: closed?.message ?? details?.reason ?? details?.message,
                channel: closed?.channel,
                rich: closed?.rich,
              },
              {
                version: details?.version ?? binding.version,
                reason: details?.reason,
              },
            );
            if (result.kind !== "settled") return;
            setOutcomes((previous) => ({ ...previous, [id]: result.outcome }));
            return { outcome: result.outcome };
          }
          const optionId = details?.pickedOptionId;
          if (
            optionId &&
            !request.options?.some((option) => option.id === optionId)
          )
            return;
          const knowledge = details?.knowledge;
          if (knowledge)
            setSettled((previous) => ({ ...previous, [id]: knowledge }));
          const refusal =
            id === "R-33" && willRefuseApproval ? approvalChanged : undefined;
          if (refusal) setWillRefuseApproval(false);
          setErrors((previous) =>
            Object.fromEntries(
              Object.entries(previous).filter(([key]) => key !== id),
            ),
          );
          const outcome = {
            verb,
            answer,
            message: details?.message,
            when: request.kind === "Approval" ? "10:42 AM" : undefined,
          };
          const until = Date.now() + (refusal ? 600 : holdTime);
          setOutcomes((previous) =>
            previous[id]
              ? previous
              : {
                  ...previous,
                  [id]: outcome,
                },
          );
          setRetained((previous) =>
            previous[id]
              ? previous
              : {
                  ...previous,
                  [id]: {
                    until,
                    pickedOptionId: details?.pickedOptionId,
                    refusal,
                  },
                },
          );
          return {
            outcome,
            held: { until, pickedOptionId: details?.pickedOptionId },
            undo: decisionActions(request).undo,
          };
        }}
        onUndo={
          linkedQueue?.onUndo ??
          ((subject) => {
            undo(subject.id);
          })
        }
        onTakeBack={(subject) => {
          setTakenBack(subject.id);
        }}
        onUndoTakeBack={() => {
          setTakenBack(undefined);
        }}
        onLeaveOutcome={(id) => {
          setRemote((current) => (current === id ? undefined : current));
        }}
        onReadChange={({ id, namespaceId, spaceId }, read) => {
          if (namespaceId !== world.org.slug) return;
          const item = visibleUpdates.find(
            ({ updateId, space }) => updateId === id && space === spaceId,
          );
          if (!item) return;
          setUnread((previous) => {
            const changed = new Set(previous);
            if (read) changed.delete(item.id);
            else changed.add(item.id);
            return changed;
          });
        }}
        onMarkAllRead={(subject) => {
          if (
            !markThrough ||
            subject.namespaceId !== world.org.slug ||
            subject.id !== markThrough.updateId
          )
            return;
          const covered = new Set(
            [
              ...records,
              ...resolved,
              ...(state === "all-server"
                ? []
                : updates.filter(
                    ({ earlier, space }) =>
                      earlier && fixtureHistory && visibleSpace(space),
                  )),
            ]
              .filter(
                ({ minutes, updateId }) =>
                  updateId && minutes >= markThrough.minutes,
              )
              .map(({ id }) => id),
          );
          setUnread(
            (previous) =>
              new Set([...previous].filter((id) => !covered.has(id))),
          );
          onMarkThrough?.(subject);
        }}
        onLoadOlder={() => {
          setOlder("loading");
        }}
        onRetry={(target) => {
          if (target === "list") setStatus("loading");
          if (target === "space") setSpaceError(false);
          if (target === "connection") {
            setRetained((previous) =>
              Object.fromEntries(
                Object.entries(previous).map(([id, entry]) => [
                  id,
                  entry && { ...entry, until: Date.now() + holdTime },
                ]),
              ),
            );
            setOffline(false);
          }
        }}
        onTransfer={(subject, person, reason) => {
          const { id } = subject;
          const transfer = management[id]?.transfer;
          const words = reason.trim();
          if (!transfer?.eligible.includes(person) || !words) return;
          if (linkedQueue) {
            void linkedQueue.onTransfer?.(subject, person, words);
            return;
          }
          setSource((previous) =>
            withAssignment(previous, id, {
              actor: reader,
              from: reader,
              to: person,
              reason: words,
              intent: transfer.intent,
            }),
          );
          navigate(`Handed to ${person}`);
        }}
        onAnswerLater={({ id }, day) => {
          if (!management[id]?.canAcknowledge || !answerDays.includes(day))
            return;
          setNotes((previous) => ({ ...previous, [id]: `Seen · by ${day}` }));
        }}
      />
    </div>
  );
}

type OwnAgentLanded =
  | "unavailable"
  | "offline"
  | "read-only"
  | "elsewhere"
  | "error"
  | "grouped"
  | "held";

const decidedElsewhere: Outcome = {
  verb: "Approved",
  answer: "Share launch material",
  actor: ownAgentViewer.name,
  channel: "On the step-up page at 10:40 AM",
  message: `${ownAgentViewer.name} approved on the step-up page at 10:40 AM`,
};

const creationUnavailable =
  "Launch notes wasn’t created. The request is still open.";

function secondApproval(state: OwnAgentState = "waiting"): OwnAgentApproval {
  return {
    ...ownAgentApproval("three", state),
    id: "R-62",
    requestKey: "R-62",
  };
}

export function useOwnAgentDecisionStory(
  requestedKind: OwnAgentCase,
  initial: OwnAgentState,
  { refuseFirstApproval = false, channel = "in Lorebay" } = {},
) {
  const { released } = intersectSampleRouteScope(useContext(SampleRouteScope));
  const creationReleased = isReleased("personal_spaces", released);
  const currentCreationReleased = useRef(creationReleased);
  useLayoutEffect(() => {
    currentCreationReleased.current = creationReleased;
  }, [creationReleased]);
  const personal = useSpaceStorySession(
    [],
    undefined,
    requestedKind === "create" && initial === "decided"
      ? "first-space"
      : "no-space",
  );
  const requestedNamespace =
    requestedKind === "create"
      ? personal.personalNamespace.slug
      : world.org.slug;
  const [opening] = useState(() => ({
    kind: requestedKind,
    requestNamespace: requestedNamespace,
    actorId: personal.personalHolder.id,
    namespaceId: personal.personalNamespace.id,
    namespace: personal.personalNamespace.slug,
    revision: personal.personalRevision,
  }));
  const { kind, requestNamespace: namespace } = opening;
  const [approval, setApproval] = useState(() =>
    ownAgentApproval(
      kind,
      kind === "create" && initial === "decided" && !personal.personalSettings
        ? "waiting"
        : initial,
      channel,
    ),
  );
  const latest = useRef(approval);
  const [refuse, setRefuse] = useState(refuseFirstApproval);
  const [error, setError] = useState<{ words: string; attempt: number }>();
  const request = ownAgentRequest(approval, namespace);
  const [created, setCreated] = useState(() =>
    kind === "create" && initial === "decided"
      ? personal.personalSettings
      : undefined,
  );
  const [declineReason, setDeclineReason] = useState<string>();

  function reject(words: string) {
    setError((previous) => ({ words, attempt: (previous?.attempt ?? 0) + 1 }));
  }

  function decide(
    requestId: string,
    verb: "Approved" | "Declined",
    decidedIn: string,
    reason?: string,
  ) {
    const current = latest.current;
    if (requestId !== current.id || ownAgentApprovalSettled(current)) return;
    if (requestedKind !== kind || requestedNamespace !== namespace) {
      reject("This request changed. It is still open.");
      return;
    }
    if (verb === "Approved" && refuse) {
      setRefuse(false);
      reject(
        "Sharing is temporarily unavailable. This request is still open. Try again later.",
      );
      return;
    }
    if (kind === "create" && verb === "Approved") {
      if (!creationReleased || !currentCreationReleased.current) {
        reject(creationUnavailable);
        return;
      }
      const result = personal.createPersonalSpace(
        { name: "Launch notes", slug: "launch-notes", visibility: "Private" },
        opening,
      );
      if (!result) {
        reject("This space changed. The request is still open.");
        return;
      }
      setCreated(result);
    }
    if (verb === "Declined") setDeclineReason(reason);
    const next = ownAgentApproval(
      kind,
      verb === "Declined" ? "declined" : "decided",
      decidedIn,
    );
    latest.current = next;
    setApproval(next);
    setError(undefined);
    const outcome = ownAgentOutcome(next, true);
    return outcome ? { outcome } : undefined;
  }

  return {
    approval,
    created,
    decide,
    declineReason,
    error,
    kind,
    namespace,
    personal,
    reject,
    request,
    recorded: approval.state !== initial || channel !== "in Lorebay",
  };
}

type OwnAgentDecisionStory = ReturnType<typeof useOwnAgentDecisionStory>;
type OwnAgentStoryProps = {
  kind: OwnAgentCase;
  state?: OwnAgentState;
  phone?: boolean;
  refuseFirstApproval?: boolean;
  landed?: OwnAgentLanded;
  inboxPaneDetails?: ReactNode;
};

export function OwnAgentInboxStory({
  kind,
  state = "waiting",
  refuseFirstApproval,
  ...rest
}: OwnAgentStoryProps) {
  const owner = useOwnAgentDecisionStory(kind, state, { refuseFirstApproval });
  return <OwnAgentInbox owner={owner} {...rest} />;
}

export function OwnAgentInbox({
  phone: phoneStory = false,
  landed,
  inboxPaneDetails,
  owner,
}: Pick<OwnAgentStoryProps, "phone" | "landed" | "inboxPaneDetails"> & {
  owner: OwnAgentDecisionStory;
}) {
  const webBase = useContext(FrameWebBase);
  const routeScope = intersectSampleRouteScope(useContext(SampleRouteScope));
  const narrow = useMedia(settingsCompactViewport);
  const phone = phoneStory || narrow;
  const grouped = landed === "grouped";
  const { approval, kind, request, personal, namespace, recorded } = owner;
  const [visit, setVisit] = useState<{
    href: string;
    scope: typeof routeScope;
  }>();
  const retainedScope = intersectSampleRouteScope(routeScope, visit?.scope);
  const retained = visit && packageRouteAddress(visit.href, retainedScope);
  const scope = retained ? retainedScope : routeScope;
  const [other, setOther] = useState(() => secondApproval());
  const [tab, setTab] = useState<InboxTab>("waiting");
  const [selected, setSelected] = useState<InboxSelection>(() => ({
    id: grouped ? "R-fold" : approval.id,
    section: ownAgentApprovalSettled(approval) ? "resolved" : "queue",
  }));
  const [filters, setFilters] = useState<FilterSelections>({});
  const [order, setOrder] = useState<InboxOrder>("default");
  const [shortcuts, setShortcuts] = useState(true);
  const [destination, setDestination] = useState<string>();

  const otherRequest = ownAgentRequest(other);
  const outcome =
    landed === "elsewhere"
      ? decidedElsewhere
      : kind === "create" && approval.state === "decided" && !owner.created
        ? undefined
        : ownAgentOutcome(approval, recorded);
  const otherOutcome = grouped ? ownAgentOutcome(other, true) : undefined;
  const requests: Request[] = grouped
    ? [
        {
          ...request,
          id: "R-fold",
          question: "2 approvals",
          ownAgentApproval: undefined,
          fold: [request, otherRequest],
        },
      ]
    : [request];
  const history = [
    ...(outcome && landed !== "elsewhere" ? [[request, outcome] as const] : []),
    ...(otherOutcome ? [[otherRequest, otherOutcome] as const] : []),
  ];
  const waiting = grouped
    ? [approval, other].filter((item) => !ownAgentApprovalSettled(item)).length
    : outcome
      ? 0
      : 1;
  const personalNamespace = kind === "create";
  function navigate(href: string) {
    const target = packageRouteAddress(href, scope);
    if (!target) return;
    if (
      target.id === "namespace" &&
      target.params.namespace === namespace &&
      personalNamespace
    )
      setVisit({ href: target.href, scope });
    else if (target.id === "inbox") {
      const named = new URL(target.href, location.origin).searchParams.get(
        "namespace",
      );
      if (!named || named === namespace) setVisit(undefined);
    } else setDestination(target.href);
  }
  const frame = {
    ...scope,
    rail: sharedFrame.rail,
    namespace: personalNamespace
      ? personal.personalNamespace
      : sharedFrame.namespace,
    viewer: personalNamespace
      ? (personal.personalIdentity?.viewer ?? ownAgentViewer)
      : ownAgentViewer,
    spaces: [],
    searchGroups: [],
    onNavigate: navigate,
    onSignOut: () => {
      setDestination("Sign out");
    },
    onSearchSelect: ({ id }) => {
      setDestination(id);
    },
  } satisfies InboxFrameOptions & typeof routeScope;
  const mountedFrame = mountedStoryFrame(frame, webBase);
  const navigation = sampleNavigation(frame, mountedFrame.onNavigate);
  const canDecide =
    landed !== "read-only" && routeIsVisible(navigation, "namespace");
  const creationBlocked =
    kind === "create" && !isReleased("personal_spaces", scope.released);
  if (retained)
    return (
      <SampleRouteScope.Provider value={scope}>
        <PersonalNamespaceStory
          session={personal}
          phone={phone}
          navigate={navigate}
        />
      </SampleRouteScope.Provider>
    );
  const inbox = (
    <InboxView
      phone={phone}
      inboxPaneDetails={
        inboxPaneDetails === undefined
          ? undefined
          : { [request.id]: inboxPaneDetails }
      }
      frame={mountedFrame}
      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}
      requests={requests}
      outcomes={{
        ...(outcome && { [request.id]: outcome }),
        ...(otherOutcome && { [other.id]: otherOutcome }),
      }}
      heldPicks={{}}
      recentOutcomes={new Set()}
      settledChanges={{}}
      updates={[]}
      resolved={history.map(([item, result]) => requestActivity(item, result))}
      unread={new Set()}
      spaces={
        grouped
          ? {
              [request.target.spaceId]: {
                name: "Crew launch",
                href: routePath("space", {
                  namespace: world.org.slug,
                  space: "crew",
                }),
              },
            }
          : {}
      }
      actors={{
        [approval.asker.name]: {
          name: approval.asker.name,
          type: "agent",
          tint: 2,
        },
      }}
      provenance={{}}
      readTime={activityTime}
      count={waiting}
      counts={sampleCounts(waiting)}
      namespaceId={namespace}
      navigation={navigation}
      decisions={Object.fromEntries(
        [request, otherRequest].map((item) => {
          const actions = decisionActions(item);
          const approved = actions.inline.Approved;
          return [
            item.id,
            {
              ...actions,
              inline: {
                ...actions.inline,
                Approved: approved && {
                  ...approved,
                  ...ownAgentApprove(
                    item.id === other.id ? "three" : kind,
                    item.question,
                  ),
                },
              },
              approveBlocked:
                item.id === approval.id && creationBlocked
                  ? "Creating a personal space is unavailable here."
                  : landed === "held"
                    ? "The launch items are still under review."
                    : undefined,
            },
          ];
        }),
      )}
      tab={tab}
      filters={filters}
      order={order}
      selected={selected}
      initiallyOpen
      initiallyResolved={history.length > 0}
      offline={landed === "offline"}
      canDecide={() => canDecide}
      remoteOutcome={landed === "elsewhere" ? approval.id : undefined}
      errors={
        owner.error
          ? { [approval.id]: owner.error.words }
          : landed === "error" && !outcome
            ? { [approval.id]: "Your approval wasn’t recorded. Approve again." }
            : undefined
      }
      unavailable={
        landed === "unavailable"
          ? {
              [approval.id]: {
                words: "Can’t be answered while Crew launch is read-only",
                when: approval.age,
              },
            }
          : undefined
      }
      destinationStatus={destination}
      onTabChange={setTab}
      onFiltersChange={setFilters}
      onOrderChange={setOrder}
      onSelect={setSelected}
      onDecision={(subject, binding, _answer, details) => {
        const selectedRequest =
          subject.id === other.id && grouped ? otherRequest : request;
        const verb = decisionVerb(selectedRequest, subject, binding, namespace);
        if (!canDecide || (verb !== "Approved" && verb !== "Declined")) return;
        if (selectedRequest.id === other.id) {
          if (ownAgentApprovalSettled(other)) return;
          const next = secondApproval(
            verb === "Declined" ? "declined" : "decided",
          );
          setOther(next);
          setSelected({ id: "R-fold", section: "queue" });
          const outcome = ownAgentOutcome(next, true);
          return outcome ? { outcome } : undefined;
        }
        if (verb === "Approved" && creationBlocked) {
          owner.reject(creationUnavailable);
          return;
        }
        const result = owner.decide(
          subject.id,
          verb,
          "in Lorebay",
          details?.reason,
        );
        if (result && grouped) setSelected({ id: "R-fold", section: "queue" });
        if (result && kind === "create" && verb === "Approved")
          navigate(personal.personalNamespace.href);
        return result;
      }}
      onUndo={() => undefined}
      onTakeBack={() => undefined}
      onUndoTakeBack={() => undefined}
      onLeaveOutcome={() => undefined}
      onReadChange={() => undefined}
      onMarkAllRead={() => undefined}
      onLoadOlder={() => undefined}
      onRetry={() => undefined}
      onTransfer={() => undefined}
      onAnswerLater={() => undefined}
    />
  );
  return <SpaceStoryLinks navigate={navigate}>{inbox}</SpaceStoryLinks>;
}
