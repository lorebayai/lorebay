import { FrameWebBase } from "../shell/app-frame";
import { sampleCounts, sampleNavigation } from "./frame";
import { routePath } from "../routes";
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
import type { KindActor } from "@lorebay/ui/kind-mark";
import { PageHeader } from "@lorebay/ui/page-header";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import { agent, world } from "@lorebay/ui/story-data";
import {
  useContext,
  useEffect,
  useState,
  type ComponentProps,
  type MouseEvent,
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
import { PersonalNamespaceStory } from "./personal-first-space-story";
import {
  accessLost,
  activityTime,
  alsoRequest,
  askedByYou,
  byline,
  decisionActions,
  decisionVerb,
  decisionStory,
  inboxPreset,
  ownAgentApproval,
  ownAgentOutcome,
  ownAgentRequest,
  ownAgentViewer,
  requests,
  resolvedActivity,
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
  state: InboxStoryState;

  phone?: boolean;
  allTab?: InboxViewProps["allTab"];
  startOffline?: boolean;
  refuseFirstApproval?: boolean;
  alsoQuestion?: boolean;
  initialRequest?: string;
  readerId?: string;
  onDecisionAttempt?: (
    ...input: Parameters<InboxViewProps["onDecision"]>
  ) => void;
  onRoutedNavigate?: (href: string, returnToRequest?: string) => void;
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
    Pick<SettingsFrameData, "settingsNamespace"> & {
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
const approvalChanged =
  "Tide changed the amount from $1,240 to $1,310. Decide again.";
const spaces = Object.fromEntries(
  Object.entries(spaceNames).map(([id, name]) => [
    id,
    { name, href: spaceHref(id) },
  ]),
);
const people = Object.fromEntries(
  world.people.map(({ name }) => [name, { name, type: "person" } as const]),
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
  channel: "In chat at 10:24",
  message: "Priya answered in chat at 10:24",
};

function initialOutcomes(
  state: InboxStoryState,
): Readonly<Record<string, Outcome>> {
  if (state === "held" || state === "offline") return { "R-31": pick };
  if (state === "resolved-elsewhere") return { "R-31": elsewhere };
  if (state === "lost")
    return {
      "R-31": {
        ...elsewhere,
        message: "Already answered by Priya in chat at 10:24",
      },
    };
  return {};
}

function sourceUpdates(state: InboxStoryState) {
  if (["all-empty", "first-run", "no-access"].includes(state)) return [];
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
  allTab,
  startOffline,
  refuseFirstApproval,
  alsoQuestion,
  initialRequest,
  onDecisionAttempt,
  linkedFrame,
  linkedQueue,
  onRoutedNavigate,
}: Scenario) {
  const webBase = useContext(FrameWebBase);
  const routeScope = useContext(SampleRouteScope);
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
  const [selected, setSelected] = useState<InboxSelection>({
    id:
      initialRequest ??
      (preset.all
        ? preset.receipt || (state === "lost-space" ? accessLost.id : "")
        : preset.receipt || preset.target),
    section:
      preset.all || openAll ? "all" : preset.receipt ? "resolved" : "queue",
  });
  const [filters, setFilters] = useState(() => filtersFor(state));
  const [order, setOrder] = useState<InboxOrder>("default");
  const [storySource, setSource] = useState<readonly InboxSampleRequest[]>(() =>
    stateRequests(baseState, state === "worst-case", true),
  );
  const source =
    linkedQueue?.requests ??
    storySource.flatMap((request) => readerQueue(request, reader));
  const [storyOutcomes, setOutcomes] = useState(() =>
    demo?.outcome ? { [preset.target]: demo.outcome } : initialOutcomes(state),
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
    if (state === "held" || state === "offline")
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
              ...stateResolved(state).flatMap(({ request, relayedBy }) =>
                relayedBy ? [request.id] : [],
              ),
            ],
      ),
  );
  const [offline, setOffline] = useState(state === "offline" || !!startOffline);
  const [willRefuseApproval, setWillRefuseApproval] =
    useState(!!refuseFirstApproval);
  const [spaceError, setSpaceError] = useState(state === "filter-error");
  const [takenBack, setTakenBack] = useState(
    state === "taken-back" ? preset.receipt : undefined,
  );
  const [peopleGroup, setPeopleGroup] = useState("Kind");
  const [peopleFilters, setPeopleFilters] = useState<FilterSelections>({});
  const [peopleMode, setPeopleMode] = useState<PeopleMode | undefined>(
    state === "asked-by-you" || state === "waiting-on-people"
      ? state
      : undefined,
  );
  const [errors, setErrors] = useState<Readonly<Record<string, string>>>(
    state === "refused"
      ? {
          [preset.target]: approvalChanged,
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
    if (href === routePath("inbox") && status === "no-access") {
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
    if (offline) return;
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
                ? { ...request, amount: "$1,310" }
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
  }, [retained, offline]);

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

  const also = alsoQuestion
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
  const actors: Record<string, KindActor> = {
    ...people,
    Rowanfield: { name: world.org.name, type: "org" },
    Lorebay: { name: "Lorebay", type: "org" },
    You: { name: reader, type: "person" },
  };
  for (const { actor: name } of updates) {
    const entry = name && agent(name);
    if (name && entry) actors[name] = { name, type: "agent", tint: entry.tint };
  }
  const provenance: Record<string, readonly ProvenanceSegment[]> = {};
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
    const actor = agent(request.asker);
    if (actor) {
      actors[request.asker] = {
        name: request.asker,
        type: "agent",
        tint: actor.tint,
      };
      const author = byline(request.asker);
      provenance[request.id] = [
        { ...author, forName: request.askerSponsor ?? author.forName },
      ];
    } else provenance[request.id] = [{ kind: "text", text: request.asker }];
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
            recipient,
            reader,
            connections: sampleRequestConnections(space),
          });
    const assignmentNote = request.assignment
      ? assignmentWords(request.assignment)
      : linkedQueue?.assignments?.[request.id]?.note;
    if (assignmentNote) {
      provenance[request.id] = [
        ...(provenance[request.id] ?? []),
        { kind: "text", text: assignmentNote },
      ];
    }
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
  const records = (
    !fixtureHistory
      ? []
      : older === "done"
        ? [...sourceUpdates(state), ...updates.filter(({ earlier }) => earlier)]
        : sourceUpdates(state)
  ).filter(({ space }) => visibleSpace(space));
  const standaloneHistory = linkedQueue
    ? []
    : allRequests.flatMap((request) =>
        request.assignment && recipientOf(request) !== reader
          ? [
              {
                ...requestActivity(request),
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
    state === "namespace-many" || state === "namespace-one"
      ? "organizations"
      : state === "space-switcher"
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
    if (!onRoutedNavigate && target.id === "goal") openRecord(target.href);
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
  const markThrough = activities.find(({ id }) => unread.has(id))?.id;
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
        (value) => ({ value, label: value }),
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
    phoneNotificationsSummary: "Waiting on you · digest 8:00",
    initialPanel: initialPanel === "organizations" ? undefined : initialPanel,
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
      appearanceActive: !(recordHref && !onRoutedNavigate) && !peopleMode,
    },
  );
  if (recordHref && !onRoutedNavigate)
    return (
      <SpaceStoryDestination
        href={recordHref}
        phone={phone}

        session={me.session}
        signedIn={me.signedIn}
        navigate={openRecord}
        onBack={() => {
          openRecord();
        }}
      />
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
            view={{
              group: peopleGroup,
              filters: peopleFilters,
              onGroup: setPeopleGroup,
              onFilters: setPeopleFilters,
            }}
            phone={phone}
            records={waitingOnOthers ? waitingOnPeople : askedByYou}
            spaces={currentSpaces}
            actors={actors}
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
        phone={phone}
        allTab={allTab}
        frame={mountedStoryFrame(
          withStorySearch(
            { ...me.frame, onNavigate: me.navigatePackage },
            onRoutedNavigate ? me.openRecord : openRecord,
          ),
          webBase,
        )}
        singleKeyShortcuts={singleKeyShortcuts}
        onSingleKeyShortcutsChange={onSingleKeyShortcutsChange}
        requests={visibleRequests}
        outcomes={outcomes}
        heldPicks={held}
        recentOutcomes={recentOutcomes}
        settledChanges={settled}
        addressedActivity={addressed}
        updates={activities}
        resolved={resolved.filter(
          ({ request }) => !request || queueMatches(filters, request),
        )}
        unread={unread}
        spaces={currentSpaces}
        actors={actors}
        provenance={provenance}
        readTime={activityTime}
        count={waiting.length}
        counts={me.frame.counts}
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
        markThrough={markThrough}
        head={{
          blocking: waiting.filter(({ blocking }) => blocking).length,
          verbs: Object.entries(requestVerbs).map(([kind, verb]) => ({
            verb,
            count: waiting.filter((request) => request.kind === kind).length,
          })),
        }}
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
        alsoDecide={
          !linkedQueue && source.length > 0 && queueMatches(filters, also)
            ? [also]
            : undefined
        }
        chatHints={chatHints}
        management={management}
        answerDays={answerDays}
        initiallyOpen={
          Boolean(initialRequest) || preset.hasPane || Boolean(demo)
        }
        initialDecisionForm={demo?.reason}
        initialKnowledgeDecline={demo?.knowledgeDecline}
        initialWriteAnswer={demo?.write}
        initiallyResolved={Boolean(preset.receipt)}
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
              : preset.receipt && !preset.all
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
            const result = writeSpaceAnswer(
              recordSession,
              request,
              "default",
              undefined,
              {
                verb,
                answer,
                message: details?.reason ?? details?.message,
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
          const outcome = { verb, answer, message: details?.message };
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
        onReadChange={({ id }, read) => {
          setUnread((previous) => {
            const changed = new Set(previous);
            if (read) changed.delete(id);
            else changed.add(id);
            return changed;
          });
        }}
        onMarkAllRead={({ namespaceId, id }) => {
          if (namespaceId === world.org.slug && id === markThrough)
            setUnread(new Set());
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
  channel: "On the step-up page at 10:40",
  message: `${ownAgentViewer.name} approved on the step-up page at 10:40`,
};

function secondApproval(state: OwnAgentState = "waiting"): OwnAgentApproval {
  return {
    ...ownAgentApproval("three", state),
    id: "R-62",
    requestKey: "R-62",
  };
}

export function OwnAgentInboxStory({
  kind,
  state = "waiting",
  phone: phoneStory = false,
  refuseFirstApproval = false,
  landed,
}: {
  kind: OwnAgentCase;
  state?: OwnAgentState;
  phone?: boolean;
  refuseFirstApproval?: boolean;
  landed?: OwnAgentLanded;
}) {
  const webBase = useContext(FrameWebBase);
  const routeScope = useContext(SampleRouteScope);
  const narrow = useMedia(settingsCompactViewport);
  const phone = phoneStory || narrow;
  const grouped = landed === "grouped";
  const personal = useSpaceStorySession([], undefined, "no-space");
  const [created, setCreated] = useState(false);
  const [approval, setApproval] = useState(() => ownAgentApproval(kind, state));
  const [other, setOther] = useState(() => secondApproval());
  const [error, setError] = useState(
    landed === "error"
      ? "Your approval wasn’t recorded. Approve again."
      : undefined,
  );
  const [refuse, setRefuse] = useState(refuseFirstApproval);
  const [tab, setTab] = useState<InboxTab>("waiting");
  const [selected, setSelected] = useState<InboxSelection>(() => ({
    id: grouped ? "R-fold" : approval.id,
    section: ownAgentApprovalSettled(approval) ? "resolved" : "queue",
  }));
  const [filters, setFilters] = useState<FilterSelections>({});
  const [order, setOrder] = useState<InboxOrder>("default");
  const [shortcuts, setShortcuts] = useState(true);
  const [destination, setDestination] = useState<string>();

  const request = ownAgentRequest(approval);
  const otherRequest = ownAgentRequest(other);
  const outcome =
    landed === "elsewhere"
      ? decidedElsewhere
      : ownAgentOutcome(approval, approval.state !== state);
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
  const recorded = [
    ...(outcome && landed !== "elsewhere" ? [[request, outcome] as const] : []),
    ...(otherOutcome ? [[otherRequest, otherOutcome] as const] : []),
  ];
  const waiting = grouped
    ? [approval, other].filter((item) => !ownAgentApprovalSettled(item)).length
    : outcome
      ? 0
      : 1;
  const frame = {
    ...routeScope,
    rail: sharedFrame.rail,
    namespace: sharedFrame.namespace,
    viewer: ownAgentViewer,
    spaces: [],
    searchGroups: [],
    onNavigate: setDestination,
    onSignOut: () => {
      setDestination("Sign out");
    },
    onSearchSelect: ({ id }) => {
      setDestination(id);
    },
  } satisfies InboxFrameOptions & typeof routeScope;
  const mountedFrame = mountedStoryFrame(frame, webBase);
  if (created)
    return (
      <PersonalNamespaceStory
        session={personal}
        phone={phone}
        navigate={(href) => {
          if (href === routePath("inbox")) setCreated(false);
        }}
      />
    );
  const inbox = (
    <InboxView
      phone={phone}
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
      resolved={recorded.map(([item, result]) => requestActivity(item, result))}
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
      namespaceId={world.org.slug}
      navigation={sampleNavigation(frame, mountedFrame.onNavigate)}
      decisions={Object.fromEntries(
        [request, otherRequest].map((item) => {
          const actions = decisionActions(item);
          const approved = actions.inline.Approved;
          const items =
            item.id === other.id
              ? 3
              : kind === "three"
                ? 3
                : kind === "twelve"
                  ? 12
                  : 1;
          const label =
            items > 1 ? `Approve ${String(items)} items` : "Approve";
          return [
            item.id,
            {
              ...actions,
              inline: {
                ...actions.inline,
                Approved: approved && {
                  ...approved,
                  label,
                  accessibleName: `${label}: ${item.question}`,
                },
              },
              approveBlocked:
                landed === "held"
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
      initiallyResolved={recorded.length > 0}
      offline={landed === "offline"}
      canDecide={landed === "read-only" ? () => false : undefined}
      remoteOutcome={landed === "elsewhere" ? approval.id : undefined}
      errors={error ? { [approval.id]: error } : undefined}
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
      onDecision={(subject, binding) => {
        const selectedRequest =
          subject.id === other.id && grouped ? otherRequest : request;
        const current = selectedRequest.ownAgentApproval;
        const verb = decisionVerb(selectedRequest, subject, binding);
        if (!current || !verb || ownAgentApprovalSettled(current)) return;
        if (verb === "Approved" && refuse) {
          setRefuse(false);
          setError(
            "Sharing is temporarily unavailable. This request is still open. Try again later.",
          );
          return;
        }
        if (kind === "create" && verb === "Approved") {
          const space = personal.createPersonalSpace(
            {
              name: "Launch notes",
              slug: "launch-notes",
              visibility: "Private",
            },
            {
              actorId: personal.personalHolder.id,
              namespace: personal.personalNamespace.slug,
              revision: personal.personalRevision,
            },
          );
          if (!space) {
            setError("This space changed. The request is still open.");
            return;
          }
          setCreated(true);
        }
        setError(undefined);
        const nextState = verb === "Declined" ? "declined" : "decided";
        const next =
          current.id === other.id
            ? secondApproval(nextState)
            : ownAgentApproval(kind, nextState);
        if (current.id === other.id) setOther(next);
        else setApproval(next);
        if (grouped) setSelected({ id: "R-fold", section: "queue" });
        const outcome = ownAgentOutcome(next, true);
        return outcome ? { outcome } : undefined;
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
  return <SpaceStoryLinks navigate={setDestination}>{inbox}</SpaceStoryLinks>;
}
