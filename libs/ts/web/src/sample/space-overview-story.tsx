import { sampleNavigation } from "./frame";
import {
  overviewQuestionSubject,
  type OverviewQuestionReceipt,
  type OverviewUndo,
} from "../views/spaces/spaces/space-overview/overview-widgets";
import { matchedQuestion } from "../views/spaces/tasks/task-page/model";
import type { SceneNavigation } from "../shell/route-navigation";
import { matchRoute, routePath } from "../routes";
import { projectStoryPinRecords } from "./story-pin-projection";
import { widget as homeWidget } from "../views/home/home-page/catalog";
import { startLayout } from "./home";
import { Link } from "@lorebay/ui/link";
import { PinnedList, type PinnedItem } from "@lorebay/ui/pin-button";
import {
  pinMutation,
  storyPinReader,
  usePinAccess,
  withStoryPins,
} from "./story-pin-controls";
import { pinKey } from "./story-pins";
import {
  goalPin,
  knowledgePin,
  goalLivePin,
  taskLivePin,
} from "./story-pin-records";
import { goalLiveSample } from "./goal-live";
import { taskLiveSample } from "./task-live";
import { requiredFixture } from "./required-fixture";
import { sampleRequestChatHint } from "./request-chat";
import {
  SpaceOverviewView,
  type OverviewWidget,
  type SpaceOverviewViewProps,
} from "../views/spaces/spaces/space-overview/space-overview-view";
import { type OverviewBody } from "../views/spaces/spaces/space-overview/overview-widgets";
import type { Request } from "../views/spaces/requests/request";
import { countPeopleRequestVerbs } from "../views/spaces/requests/waiting-on-people/waiting-on-people-view";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import {
  TasksListView,
  type TasksListAddress,
} from "../views/spaces/tasks/tasks-list/tasks-list-view";
import {
  countsFor,
  entriesIn,
  folderNumbers,
} from "../views/spaces/knowledge/library/model";
import { spaceActivityAddress } from "../shell/app-frame";
import { SampleAppFrame } from "./frame-search";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import { type DeadlineRecord } from "@lorebay/ui/deadlines";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { Notice } from "@lorebay/ui/notice";
import { type StateChipTone } from "@lorebay/ui/state-chip";
import {
  agent,
  person,
  storyAgentSpendInput,
  world,
} from "@lorebay/ui/story-data";
import { Tile } from "@lorebay/ui/tile";

import type { PageWidget } from "@lorebay/ui/widget-grid";
import { Coins, Tag, Wrench } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import {
  activeCrewAgents,
  addSpaceWidgetToHome,
  type SpaceHomeWidgetKind,
  currentSpaceFrame,
  heldSpaceRequest,
  savedSpaceRequest,
  writeSpaceAnswer,
  spaceWaitingRequests,
  spaceRequestAuthority,
  spaceRequestConnections,
  currentFileRecords,
  mayReadSpace,
  membersOf,
  projectSpaceTask,
  roomTaskRecords,
  spaceTaskAt,
  SpaceStoryDestination,
  SpaceStoryLinks,
  spaceGlyphs,
  spaceColors,
  spaceWidgetLayout,
  type SpaceStoryContext,
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
  partnerAgent,
} from "./space-story-route";
import { partnerRequest } from "./space-waiting";
import { addressedGoal, listGoalFixtures } from "./space-goals";

import {
  crewTaskResultHistory,
  pendingTaskRequests,
  taskReviewRequestId,
} from "./space-tasks";
import { projectSpaceStream } from "./space-stream";
import { knowledgeDate, spaceKnowledgeRoot } from "./knowledge";
import {
  contentWritable,
  currentSpaceAccess,
  goalAfterMemberChange,
  initialMemberState,
  spaceLead,
} from "./space-access";
import { sharedFrame } from "./frame";
import { requests, stressRequests } from "./home";
import { catalogPinSeed, fileCatalog } from "./space-file-catalog";
import {
  arranged,
  gallery,
  goals,
  names,
  overviewDay,
  overviewDeadlines,
  overviewGoalState,
  overviewOutcomes,
  overviewWork,
  overviewWorkHistory,
  templates,
  widget,
  widgets,
  type WidgetKey,
} from "./space-overview-data";
import {
  overviewCatalogPins,
  overviewLive,
  overviewResults,
} from "./space-overview-widget-data";
import {
  addressState,
  cards,
  changesIn,
  visibleCard,
  crewAddress,
  sampleSpaceNotice,
  spaceStoryViewer,
  spaceActor,
} from "./spaces-shared";
import css from "../views/spaces/spaces/space-content.module.css";
import { partnerJoinPrompt, useSpaceMenu } from "./space-menu";

const freshStates = [
  "new-space",
  "phone-new-space",
  "setup-personal",
  "setup-join",
  "setup-agent-joined",
  "setup-agent-idle",
  "invite-on-setup-card",
  "invite-by-people-count",
  "setup-with-request",
  "setup-personal-line",
];
const requestStates = ["setup-with-request", "setup-personal-line"];

const firstRequest = requiredFixture(
  requests.find(({ id }) => id === "R-31"),
  "R-31",
);
const reviewRequest = requests.find(({ id }) => id === "R-35");
const joinCopiedReceipt = "Join prompt copied";
const tones: Record<string, StateChipTone> = {
  "Off track": "off",
  "At risk": "risk",
  "On track": "on",
  Waiting: "off",
  Working: "info",
  Failed: "off",
  Idle: "neutral",
  Quiet: "neutral",
};
const homeKinds: Partial<Record<WidgetKey, SpaceHomeWidgetKind>> = {
  goals: "goals",
  waiting: "waiting",
  agents: "agents",
  live: "live",
  results: "results",
  spend: "spend",
  changes: "changes",
  feed: "feed",
  knowledge: "knowledge",
  returned: "returned",
};
const galleryQuestions: Record<string, string> = {
  Attention: "What is waiting on me?",
  Outcomes: "Are my goals getting done?",
  Agents: "What are my agents doing?",
  "Catch-up": "What changed while I was away?",
  Knowledge: "Is the knowledge I rely on sound?",
  Shortcuts: "Where do I go next?",
};
const goalKeys = ["G-1", "G-4", "G-5"];

function Faces({
  names,
  square,
}: {
  names: readonly string[];
  square?: boolean;
}) {
  if (!names.length) return null;
  return (
    <span className={css.actor} role="img" aria-label={names.join(", ")}>
      {names.map((name, index) =>
        square ? (
          <Tile
            key={String(index) + name}
            size="xs"
            letter={Array.from(name)[0] ?? ""}
            tone={
              agent(name)?.tint === 2
                ? "tint-2"
                : agent(name)?.tint === 3
                  ? "tint-3"
                  : "tint-1"
            }
          />
        ) : (
          <Avatar key={String(index) + name} size="sm" aria-hidden="true">
            <AvatarFallback>{name[0]}</AvatarFallback>
          </Avatar>
        ),
      )}
    </span>
  );
}
const crewDeadlines: readonly DeadlineRecord[] = [
  {
    id: "R-34",
    spaceId: "crew",
    kind: "request",
    title: "Pay Tidewater Print for October?",
    due: "2026-11-28",
    time: "17:00",
    recipient: "Elena Ortiz",
    asker: { kind: "agent", name: "Tide", letter: "T", tone: "tint-3" },
  },
  {
    id: "G-1",
    spaceId: "crew",
    kind: "goal",
    title: "Crew launch",
    start: "2026-10-12",
    due: "2026-12-10",
    health: "off",
    healthLabel: "Off track",
    owner: { kind: "person", name: "Elena Ortiz" },
  },
  {
    id: "G-4",
    spaceId: "crew",
    kind: "goal",
    title: "Crew pricing page",
    start: "2026-10-19",
    due: "2026-12-16",
    health: "risk",
    healthLabel: "At risk",
    owner: { kind: "person", name: "Miles Carter" },
  },
  {
    id: "G-5",
    spaceId: "crew",
    kind: "standing-goal",
    title: "Crew launch webinar",
    ends: ["2026-12-20"],
    health: "on",
    healthLabel: "On track",
    owner: { kind: "person", name: "Miles Carter" },
  },
];

function LiveTasksPanel({
  navigation,
  namespace,
  spaceId,
  spaceSlug,
  reader,

  tasks,
  onOpen,
  onClose,
  offline,
  onRetry,
}: {
  reader: string;

  tasks: readonly Task[];
  onOpen: (id: string) => void;
  onClose: () => void;
  offline: boolean;
  onRetry: () => void;
} & SceneNavigation) {
  const phone = useMedia(
    "(width < 640px), (height <= 430px) and (orientation: landscape) and (pointer: coarse)",
  );
  const [address, setAddress] = useState<TasksListAddress>({
    mode: "list",
    groupBy: "status",
    query: "",
    sort: "priority",
    filters: { group: ["working", "waiting"] },
  });
  return (
    <TasksListView
      navigation={navigation}
      namespace={namespace}
      spaceId={spaceId}
      spaceSlug={spaceSlug}
      presentation="side-panel"
      phone={phone}

      state={offline ? "offline" : "ready"}
      reader={reader}
      tasks={tasks}
      address={address}
      onAddress={setAddress}
      onOpen={onOpen}
      onBack={onClose}
      onRetry={onRetry}
    />
  );
}

function OverviewStory({
  state = "default",
  phone = false,

  widgetSize,
  spaceContext,
  linkedSession,
  setupCardLine,
}: {
  state?: string;
  phone?: boolean;

  widgetSize?: PageWidget["size"];
  spaceContext?: SpaceStoryContext;
  linkedSession?: ReturnType<typeof useSpaceStorySession>;
  setupCardLine?: ReactNode;
}) {
  const fresh = freshStates.includes(state) || state === "empty-widgets";
  const mixed = [
    "mixed-pins",
    "mixed-pins-viewer",
    "edit-pinned",
    "home-pin-limit",
  ].includes(state);
  const inheritedReader = useSpaceStoryReader();
  const routedFrame = useRoutedSpaceFrame();
  const worldSpace = world.spaces.find(
    ({ id }) => id !== "crew" && id === (inheritedReader?.spaceId ?? state),
  );
  const spaceId = worldSpace?.id ?? (fresh ? "partner-launch" : "crew");
  const selectedTemplate = templates.find(({ id }) => id === state);
  const widgetReview = widgetSize !== undefined;
  const initial = widgetReview
    ? [
        widget("live", widgetSize),
        widget("results", widgetSize),
        widget("pinned", widgetSize),
      ]
    : fresh || worldSpace
      ? requiredFixture(templates[0], "Balanced layout").items
      : (selectedTemplate?.items ??
        (state === "all-widgets"
          ? (Object.keys(widgets) as WidgetKey[]).map((key) => widget(key, "M"))
          : mixed
            ? [widget("pinned", "L"), ...arranged]
            : state === "live-tasks-panel"
              ? [widget("live", "M"), ...arranged]
              : arranged));
  const profile = inheritedReader?.viewer ?? spaceStoryViewer(state);
  const ownSession = useSpaceStorySession(
    [],
    fresh || state === "worst-case" ? state : undefined,
  );
  const linkSession = linkedSession ?? ownSession;
  const localMembers = worldSpace
    ? membersOf(linkSession, spaceId).state
    : undefined;
  const localAccess = worldSpace
    ? currentSpaceAccess(
        inheritedReader?.access ?? {
          id: "elena",
          role: "Viewer",
          availability: "ready",
        },
        membersOf(linkSession, spaceId),
      )
    : undefined;
  const knowledgeReader = inheritedReader?.access.id ?? world.me.personal;
  const knowledge =
    linkSession.knowledge[`${knowledgeReader}:${spaceId}`] ??
    spaceKnowledgeRoot(spaceId);
  const knowledgeNumbers = folderNumbers(knowledge);
  const publishedEntries = new Set(
    entriesIn(knowledge)
      .filter(({ proposed, removed }) => !proposed && !removed)
      .map(({ id }) => id),
  );
  const knowledgeFixes = countsFor(
    knowledge,
    false,
    true,
    knowledgeDate,
    publishedEntries,
  ).fix;
  const knowledgeReads = knowledgeNumbers.daily.map((value, index) => ({
    id: String(index + 12),
    label: `Nov ${String(index + 12)}`,
    value,
  }));
  const [items, setItems] = spaceWidgetLayout(
    linkSession,
    spaceId,
    "overview",
    state === "setup-personal-line"
      ? initial.filter(({ kind }) => kind !== "waiting")
      : initial,
  );
  const [sceneTemplate, setSceneTemplate] = useState(
    selectedTemplate?.id ?? "balanced",
  );
  const template = worldSpace
    ? (linkSession.overviewTemplates[spaceId] ?? "balanced")
    : sceneTemplate;
  function setTemplate(value: string) {
    if (worldSpace)
      linkSession.setOverviewTemplates((current) => ({
        ...current,
        [spaceId]: value,
      }));
    else setSceneTemplate(value);
  }
  const [editState, setEditState] = useState(
    ["editing", "gallery", "conflict", "edit-pinned"].includes(state)
      ? "edit"
      : "saved",
  );
  const [galleryOpen, setGalleryOpen] = useState(
    state === "gallery" ? "open" : "closed",
  );
  const [templatesOpen, setTemplatesOpen] = useState(false);
  const [chosen, openRecord] = useState(
    state === "live-tasks-panel" ? "live-tasks" : "",
  );
  const [, setDecision] = useState(false);
  const [streamGroup, setStreamGroup] = useState<"Kind" | "Person" | "Goal">(
    "Kind",
  );
  const [streamFilters, setStreamFilters] = useState<
    Readonly<Record<string, readonly string[]>>
  >({});
  const [conflict, setConflict] = useState(state === "conflict");
  const [recovered, setRecovered] = useState(false);
  const [failed, setFailed] = useState(state === "failed");
  const [suggestion, setSuggestion] = useState(state === "widget-suggestion");
  const [receipt, setReceipt] = useState("");
  const [submitted, setSubmitted] = useState<{
    request: Request;
    reader: string;
    words: string;
  }>();
  const [shortcuts, setShortcuts] = useState(true);
  const [phoneFooter, setPhoneFooter] = useState<HTMLDivElement | null>(null);
  const readOnly =
    spaceContext?.archived ||
    state.startsWith("read-only") ||
    (state === "offline" && !recovered);
  const mayAct =
    !readOnly &&
    !state.endsWith("viewer") &&
    localAccess?.role !== "Viewer" &&
    (inheritedReader?.writable ?? true);
  const mayEdit =
    mayAct &&
    state !== "contributor" &&
    (localAccess
      ? spaceLead(localAccess)
      : inheritedReader?.access.role !== "Contributor");
  const countsFocus = useRef<HTMLSpanElement | null>(null);
  const joinArrival = useRef<number | undefined>(undefined);
  const editPinTray = useRef<HTMLDivElement>(null);
  const [unpinnedPins, setUnpinnedPins] = useState<
    Record<
      string,
      {
        index: number;
        item: PinnedItem;
        mutate: ReturnType<typeof pinMutation>;
      }
    >
  >({});
  const setupSpaceId = spaceId;
  const setupReaderKey = `${setupSpaceId}:${profile.name}`;
  const setupHidden = Boolean(linkSession.setupHidden[setupReaderKey]);
  const title =
    worldSpace?.name ??
    spaceContext?.name ??
    (fresh ? "Partner launch" : "Crew launch");
  const href = spaceContext
    ? routePath("space", { namespace: "rowanfield", space: spaceContext.slug })
    : routePath("space", { namespace: "rowanfield", space: spaceId });
  const [destination, setDestination] = useSpaceStoryNavigation(href);
  const worst = state === "worst-case";
  const requestReader = localAccess
    ? {
        viewer: profile,
        access: localAccess,
        writable: mayAct,
        namespaceHeld: inheritedReader?.namespaceHeld ?? false,
      }
    : inheritedReader;
  const hasRequest =
    !spaceContext?.archived && (requestStates.includes(state) || !fresh);
  const seededRequest = worldSpace
    ? undefined
    : fresh
      ? partnerRequest
      : worst
        ? (stressRequests[0] ?? firstRequest)
        : firstRequest;
  const pending = hasRequest
    ? spaceWaitingRequests(linkSession, spaceId, seededRequest).map(
        (record) => ({
          record,
          authority: spaceRequestAuthority(
            linkSession,
            record,
            state,
            requestReader,
          ),
        }),
      )
    : [];
  const ownRequests = pending.filter(
    ({ authority }) => authority.assigned === profile.name,
  );
  const request =
    seededRequest ??
    ownRequests.find(
      ({ record, authority }) =>
        record.kind === "Question" &&
        authority.canAct &&
        (record.options?.length || record.goalAction === "provide"),
    )?.record;
  const answer = request && savedSpaceRequest(linkSession, request);
  const assignment =
    request &&
    spaceRequestAuthority(linkSession, request, state, requestReader);
  const held =
    request &&
    assignment &&
    heldSpaceRequest(linkSession, request, assignment.access);
  const answerSubject =
    request && overviewQuestionSubject(world.org.slug, spaceId, request);
  const undo: OverviewUndo | undefined =
    mayAct && held
      ? ({ subject, optionId }) => {
          if (
            matchedQuestion(answerSubject, subject, optionId) &&
            optionId === held.optionId
          )
            writeSpaceAnswer(linkSession, request, state, requestReader);
        }
      : undefined;
  const heldReceipt: OverviewQuestionReceipt | undefined =
    held?.optionId && answerSubject
      ? {
          subject: answerSubject,
          optionId: held.optionId,
          outcome: held.outcome,
        }
      : undefined;
  const spaceMembers = membersOf(linkSession, spaceId);
  const baseGoals = listGoalFixtures("default", mayAct, spaceId, profile.name);
  const savedGoals = spaceMembers.findings.collection(spaceId)?.goals;
  const localGoals = (savedGoals ?? baseGoals).map((goal) => {
    const current = goalAfterMemberChange(
      goal,
      spaceMembers.state,
      profile.name,
    );
    return spaceMembers.findings.read(current) ?? current;
  });
  const projectedGoal = (record: (typeof localGoals)[number]) => ({
    key: record.key,
    title: record.title,
    status: record.finished ?? record.health,
    owner: record.owner,
    detail: worldSpace && record.reason === record.title ? "" : record.reason,
    pips: record.checks.map(({ state }) => state),
  });
  const goalSet =
    worldSpace || fresh || savedGoals
      ? localGoals.map(projectedGoal)
      : goals.map((goal, index) => {
          const key = requiredFixture(goalKeys[index], "Overview goal");
          const source = addressedGoal(
            crewAddress + "/goals/" + key,

            mayAct,
            profile.name,
          );
          const record = linkSession.goals.read(
            source &&
              goalAfterMemberChange(
                source,
                linkSession.members.state,
                profile.name,
              ),
          );
          return record && record !== source
            ? projectedGoal(record)
            : {
                ...goal,
                key,
                title:
                  worst && index === 0 ? (names[0] ?? goal.title) : goal.title,
              };
        });
  const taskReader = {
    name: profile.name,
    role:
      localAccess?.role ?? inheritedReader?.access.role ?? ("Owner" as const),
    writable: mayAct,
  };
  const roomTasks = roomTaskRecords(
    linkSession,
    spaceId,

    taskReader,
  ).map((task) =>
    projectSpaceTask(
      linkSession,
      task,
      taskReader,
      membersOf(linkSession, spaceId).state,
    ),
  );
  const localPeople = localMembers?.rows.filter(({ left }) => !left) ?? [];
  const localAgents = localPeople.flatMap(({ agents }) => agents);
  const localAgentWork = new Map(
    localAgents.map(({ id, name }) => {
      const tasks = roomTasks.filter(({ agent }) => agent === name);
      const task =
        tasks.find(
          ({ status }) => status === "waiting" || status === "working",
        ) ??
        tasks.find(({ status }) => status === "failed" || status === "quiet");
      const goal = localGoals.find(
        (record) => !record.finished && record.agent?.name === name,
      );
      return [
        id,
        {
          title: task?.title ?? goal?.title,
          href: task?.href ?? goal?.href,
        },
      ];
    }),
  );
  const crewPeople = (
    linkSession.members.state ?? initialMemberState("default")
  ).rows.filter(({ left }) => !left);
  const partnerPeople =
    linkSession.partnerMembers.state?.rows.filter((row) => !row.left) ?? [];
  const requiredSetup = ["setup-personal", "setup-join"].includes(state);
  const connected =
    state === "setup-join" || linkSession.setupConnected[setupReaderKey];
  const sponsored = partnerPeople
    .find(({ name }) => name === profile.name)
    ?.agents.some(({ join }) => !join);
  const complete = sponsored || (!requiredSetup && localGoals.length > 0);
  const step = requiredSetup ? (connected ? "join" : "connect") : "optional";
  const setupEligible =
    fresh &&
    !widgetReview &&
    mayAct &&
    !linkSession.setupDismissed[setupSpaceId];
  const setupVisible = setupEligible && !complete && !setupHidden;
  const setupRole = inheritedReader?.access.role ?? "Owner";
  const people = worldSpace ? localPeople : fresh ? partnerPeople : crewPeople;
  const peopleFaces = people.slice(0, 3).map(({ name }) => name);
  const agentMembers = worldSpace
    ? localAgents.filter(({ join }) => !join)
    : fresh
      ? partnerPeople.flatMap((row) => row.agents.filter(({ join }) => !join))
      : activeCrewAgents(linkSession, spaceContext?.connectedAgents);
  const agentSet = agentMembers.map(({ id, name, harness, tint }) => {
    const sponsor = people.find(({ agents }) =>
      agents.some((entry) => entry.id === id),
    );
    return {
      id,
      name,
      harness,
      tone:
        tint === 2
          ? ("tint-2" as const)
          : tint === 3
            ? ("tint-3" as const)
            : ("tint-1" as const),
      sponsor: sponsor && { id: sponsor.id, name: sponsor.name },
    };
  });
  const joinAge = linkSession.partnerJoinAge;
  const taskGoals = new Map(goalSet.map(({ key, title }) => [key, title]));
  const workTasks = roomTasks.map((task) => {
    const goalLabel = task.goal && taskGoals.get(task.goal);
    return goalLabel ? { ...task, goalLabel } : task;
  });
  const work = overviewWork(
    { id: spaceId, name: title },
    workTasks,
    agentSet,
    fresh && joinAge ? { agentId: partnerAgent.id, age: joinAge } : undefined,
  );
  const taskTargets = new Map(roomTasks.map((task) => [task.key, task]));
  const workViewer = person(profile.name);
  const chatHint =
    request && mayAct && assignment?.canAct && !answer && !held
      ? sampleRequestChatHint({
          request,
          recipientId: assignment.assignedId,
          readerId: assignment.access.id,
          askerId: request.askerId,
          authoringAgents: assignment.task?.agentId
            ? [assignment.task.agentId]
            : undefined,
          connections: spaceRequestConnections(
            linkSession,
            request.target.spaceId,
          ),
        })
      : undefined;
  const catalogRecords = worldSpace
    ? undefined
    : currentFileRecords(linkSession);
  const ownQuestion = ownRequests.find(
    ({ record }) =>
      record.id === request?.id && record.target.href === request.target.href,
  )?.record;
  const ownReview = ownRequests.find(
    ({ record, authority }) =>
      record.id === reviewRequest?.id && authority.canAct,
  )?.record;
  const others = [
    ...ownRequests,
    ...pending.filter(({ authority }) => authority.assigned !== profile.name),
  ]
    .filter(({ record }) => record !== ownQuestion && record !== ownReview)
    .map(({ record, authority }) => ({
      id: (record.target.href ?? record.target.spaceId) + ":" + record.id,
      preview: record.id === (ownQuestion && !worldSpace ? "o4" : request?.id),
      agent: record.asker,
      q: record.question,
      who: authority.assigned,
      age: record.age,
      minutes: record.minutes,
    }));
  const waitCount = pending.length;
  const verbCounts = countPeopleRequestVerbs(
    pending.map(({ record }) => record),
  ).map(({ verb, count }) => ({ label: "to " + verb, count }));
  const blockingCount = pending.filter(({ record }) => record.blocking).length;
  const oldestWait = pending[0]?.record.age;
  const decide: NonNullable<
    Extract<OverviewWidget["content"], { type: "waiting" }>["decide"]
  > = (subject, answer, optionId) => {
    if (
      !request ||
      !matchedQuestion(answerSubject, subject, optionId) ||
      !mayAct ||
      !assignment?.canAct ||
      held ||
      savedSpaceRequest(linkSession, request)
    )
      return;
    writeSpaceAnswer(
      linkSession,
      request,
      state,
      requestReader,
      { verb: "Answered", answer },
      { pickedOptionId: optionId },
    );
    setDecision(false);
    setSubmitted(
      optionId ? undefined : { request, reader: profile.name, words: answer },
    );
  };
  const submittedAnswer =
    submitted &&
    submitted.reader === profile.name &&
    submitted.request.target.spaceId === spaceId
      ? savedSpaceRequest(linkSession, submitted.request)
      : undefined;
  const activeCards = cards.flatMap((card) => {
    if (card.space !== (worldSpace?.id ?? "crew") || card.pending) return [];
    const shown = visibleCard(
      projectSpaceStream(card, linkSession, profile.name),
      linkSession.mute,
    );
    return shown ? [shown] : [];
  });
  const unseenCards = activeCards.filter(
    (card) =>
      !card.seen &&
      changesIn(card).some((id) => !linkSession.seen.includes(id)),
  );
  const unseenChanges = unseenCards
    .flatMap(changesIn)
    .filter((id) => !linkSession.seen.includes(id));
  const overviewCards = worldSpace
    ? activeCards.filter(
        ({ key }) =>
          !key ||
          localGoals.some((goal) => goal.key === key) ||
          roomTasks.some((task) => task.key === key),
      )
    : activeCards;
  const hasFeedAuthor = (name: string) =>
    !worldSpace ||
    localPeople.some((person) => person.name === name) ||
    localAgents.some((agent) => agent.name === name);
  function feedSummary(card: (typeof activeCards)[number]) {
    if (!hasFeedAuthor(card.author)) {
      const joined = card.changes.some(
        ({ kind, status }) =>
          kind === "Member and work changes" && status === "Joined",
      );
      return joined ? "Space membership changed" : undefined;
    }
    return (
      card.summary ??
      (worldSpace ? card.changes[0]?.text : card.headline) ??
      card.changes[0]?.text
    );
  }
  const space = { id: spaceId, name: title, href };
  const [seedCatalog] = useState(() => fileCatalog("default", world.me.name));
  const catalog =
    spaceId === "crew" ? (linkSession.catalog ?? seedCatalog) : undefined;
  const widgetRequests = pending.map(({ record, authority }) => ({
    record,
    assigned: authority.assigned,
    canAct: mayAct && authority.canAct,
  }));
  const [liveNow] = useState(Date.now);
  const liveViewer = {
    id: workViewer?.id ?? profile.name,
    name: profile.name,
    role: mayAct ? ("member" as const) : ("viewer" as const),
  };
  const live = overviewLive(
    space,
    roomTasks,
    localGoals,
    agentSet,
    people.map(({ name }) => name),
    widgetRequests,
    liveViewer,
    liveNow,
  );
  const { results, historicalArrivals } = overviewResults(
    space,
    roomTasks,
    localGoals,
    widgetRequests,
    spaceId === "crew"
      ? crewTaskResultHistory(spaceMembers.state?.results)
      : spaceMembers.state?.results,
    catalog,
  );
  const pinReader = storyPinReader(
    inheritedReader?.access.id ?? localAccess?.id,
    profile.name,
  );
  const pinRole = currentSpaceAccess(
    inheritedReader?.access ??
      localAccess ?? {
        id: pinReader.id,
        role: state.endsWith("viewer")
          ? "Viewer"
          : state === "contributor"
            ? "Contributor"
            : "Owner",
        availability: readOnly ? "read-only" : "ready",
      },
    spaceMembers,
  );
  const spaceMenu = useSpaceMenu({
    phone,

    access: pinRole,
    session: spaceMembers,
    visible: true,
    spaceId,
    spaceName: title,
    navigate: setDestination,
    counts: { peopleCount: people.length, agentCount: agentMembers.length },
    routeMembers: false,
  });
  const pinAccess = {
    readable:
      addressState(state) === "ready" &&
      !spaceContext?.deleted &&
      mayReadSpace(linkSession, space.id, pinReader.id),
    writable: mayAct && contentWritable(pinRole),
    lead: spaceLead(pinRole),
  };
  usePinAccess(linkSession.pins, space.id, pinReader, pinAccess);
  const pinDestination = { kind: "space", space: space.id } as const;
  const filePinSeeds = catalog ? catalogPinSeed(catalog, space.id) : [];
  const samples = mixed
    ? [
        ...localGoals
          .filter(({ key }) => key === "G-1")
          .map((goal) => goalPin(goal, space.id)),
        ...entriesIn(knowledge)
          .filter(({ id }) => id === "crew-plan-limits")
          .map((entry) =>
            knowledgePin(entry, href + "/knowledge/" + entry.id, space.id),
          ),
        goalLivePin(goalLiveSample("default")),
        taskLivePin(taskLiveSample("working")),
      ]
    : [];
  const fallback = [
    ...samples.map((record, index) => ({
      ...record,
      by: world.me.name,
      order: index - samples.length,
    })),
    ...filePinSeeds,
  ];
  function pinSeed() {
    return {
      pins: fallback,
      adopt:
        catalog &&
        (() => {
          linkSession.setCatalog((current) => current ?? catalog);
        }),
    };
  }
  useLayoutEffect(() => {
    linkSession.pins.rememberSpaceSeed(space.id, pinSeed);
    if (mixed) {
      const seed = pinSeed();
      linkSession.pins.seed(pinDestination, seed.pins);
      seed.adopt?.();
      const layoutKey = `${space.id}:overview` as const;
      linkSession.setLayouts((current) =>
        current[layoutKey] ? current : { ...current, [layoutKey]: items },
      );
      linkSession.setHomeLayout((current) => {
        if (current) return current;
        const home = startLayout(
          state.endsWith("viewer") ? "viewer" : "default",
        );
        return { ...home, items: [...home.items, homeWidget("pinned", "M")] };
      });
    }
    if (state === "home-pin-limit") {
      const first = samples.find(({ kind }) => kind === "entry");
      if (!first) return;
      linkSession.pins.seed({ kind: "home", reader: pinReader }, [
        { ...first, by: pinReader.name, order: 0 },
        ...Array.from({ length: 99 }, (_, index) => ({
          space: "archived-partner-reviews",
          id: "G-" + String(index + 1),
          title: "Partner review " + String(index + 1),
          kind: "goal" as const,
          by: pinReader.name,
          order: index + 1,
        })),
      ]);
    }
  });
  const savedPins = linkSession.pins
    .pins(pinDestination, fallback)
    .filter((pin) => linkSession.pins.readable(pin, pinReader));
  const pins = overviewCatalogPins(
    space,
    projectStoryPinRecords(
      linkSession,
      space,
      knowledgeReader,
      { name: profile.name, role: pinRole.role, writable: pinAccess.writable },
      savedPins,
    ),
    catalog,
    linkSession.pinFileRecords(knowledgeReader),
  );
  const pinKinds = {
    goal: "Goal",
    entry: "Entry",
    "live-view": "Live view",
    file: "File",
    link: "Link",
  } as const;
  const editPins = savedPins.flatMap((pin) => {
    const tile = pins.find(({ id }) => pinKey(pin) === id);
    return tile
      ? [
          {
            id: pinKey(pin),
            name: tile.title,
            kind: pinKinds[pin.kind],
            space: title,
            pinnedBy: pin.by,
            pinned: true,
          },
        ]
      : [];
  });
  const forgetUnpinned = (id: string) => {
    setUnpinnedPins((current) =>
      Object.fromEntries(Object.entries(current).filter(([key]) => key !== id)),
    );
  };
  const trayPins: PinnedItem[] = editPins.filter(({ id }) => !unpinnedPins[id]);
  for (const { index, item } of Object.values(unpinnedPins))
    trayPins.splice(index, 0, item);
  const widgetAddress: Partial<Record<WidgetKey, string>> = worldSpace
    ? {
        goals: href + "/goals",
        waiting: routePath("inbox") + "?space=" + spaceId,
        agents: href + "/members",
        returned:
          routePath("tasks", {
            namespace: world.org.slug,
            space: spaceContext?.slug ?? spaceId,
          }) + "?view=outcomes",
        deadlines: href + "/goals?sort=deadline",
        changes: spaceActivityAddress(href),
        feed: spaceActivityAddress(href),
      }
    : {
        goals: href + "/goals",
        waiting: routePath("inbox") + "?space=" + (fresh ? "crew" : spaceId),
        agents: routePath("my_agents"),
        results: routePath("files", {
          namespace: world.org.slug,
          space: spaceContext?.slug ?? spaceId,
        }),
        returned:
          routePath("tasks", {
            namespace: world.org.slug,
            space: spaceContext?.slug ?? spaceId,
          }) + "?view=outcomes",
        deadlines: href + "/goals?sort=deadline",
        changes: spaceActivityAddress(href),
        feed: spaceActivityAddress(href),
        knowledge: href + "/knowledge",
      };
  const cardsByKey = Object.fromEntries(
    Object.entries(widgets).map(([kind, [title, , , icon]]) => [
      kind,
      { title, icon },
    ]),
  ) as Record<WidgetKey, Pick<OverviewWidget, "title" | "icon">>;

  function goRecord(kind: string) {
    const widgetHref = widgetAddress[kind as WidgetKey];
    if (
      ["feed", "results", "deadlines", "waiting"].includes(kind) &&
      widgetHref
    )
      setDestination(widgetHref);
    else if (kind === "lark" && !worldSpace)
      setDestination(routePath("agent", { name: "lark" }));
    else if (kind.startsWith("T-")) setDestination(href + "/tasks/" + kind);
    else openRecord(kind);
  }
  function addWidget(kind: WidgetKey, size: PageWidget["size"] = "M") {
    const newItem = {
      ...widget(kind, size),
      id: `${kind}-${crypto.randomUUID()}`,
    };
    setItems((current) => [...current, newItem]);
    setReceipt(`${widgets[kind][0]} added`);
    setSuggestion(false);
    return newItem.id;
  }
  function closeEdit() {
    setConflict(false);
    setEditState("saved");
    setGalleryOpen("closed");
    setTemplatesOpen(false);
  }
  const canEdit = mayEdit && addressState(state) === "ready";
  const saveLayout = (next: readonly PageWidget[], chosen?: string) => {
    setItems(next);
    if (chosen) setTemplate(chosen);
    closeEdit();
    setReceipt("Saved. Everyone in this space sees this layout.");
  };
  const editor: SpaceOverviewViewProps["layout"]["editor"] =
    canEdit && editState === "edit"
      ? {
          template,
          afterToolbar:
            !pinAccess.lead || !pinAccess.writable ? undefined : (
              <div ref={editPinTray}>
                <PinnedList
                  phone={phone}
                  items={trayPins}
                  onPinnedChange={(id, next) => {
                    if (next) {
                      const entry = unpinnedPins[id];
                      if (!entry) return false;
                      forgetUnpinned(id);
                      return entry.mutate(true, "undo");
                    }
                    const pin = savedPins.find(
                      (candidate) => pinKey(candidate) === id,
                    );
                    const index = trayPins.findIndex((item) => item.id === id);
                    const item = trayPins[index];
                    if (!pin || !item) return false;
                    const mutate = pinMutation(
                      linkSession.pins,
                      pinDestination,
                      { ...pin, title: item.name },
                      pinReader,
                    );
                    setUnpinnedPins((current) => ({
                      ...current,
                      [id]: {
                        index,
                        mutate,
                        item: {
                          ...item,
                          pinned: false,
                          undoUntil: Date.now() + 10_000,
                        },
                      },
                    }));
                    setTimeout(forgetUnpinned, 10_000, id);
                    return mutate(false);
                  }}
                />
              </div>
            ),
          cancel: closeEdit,
          save: (next, choice) => {
            if (state === "conflict") setConflict(true);
            else saveLayout(next, choice);
          },
          catalog: {
            widgetOrder: gallery.map((widget) => widget.kind),
            groups: Object.entries(
              Object.groupBy(gallery, (entry) => entry.group),
            ).map(([group, records]) => ({
              id: group,
              title: group,
              question: galleryQuestions[group] ?? group,
              widgets: records.map((entry) => ({
                id: entry.kind,
                title: entry.title,
                description: entry.description,
                defaultSize: "S",
              })),
            })),
            templates: templates.map((t) => ({ ...t, description: t.job })),
            galleryOpen: galleryOpen === "open",
            onGallery: (open) => {
              setGalleryOpen(open ? "open" : "closed");
            },
            templatesOpen,
            onTemplates: (open) => {
              setTemplatesOpen(open);
            },
            onAdded: (kind) => {
              setReceipt(widgets[kind as WidgetKey][0] + " added");
              setSuggestion(false);
            },
          },
          conflict: conflict
            ? {
                title: "Priya changed the layout 2 minutes ago",
                dismiss: () => {
                  setConflict(false);
                },
                latest: () => {
                  setItems(
                    requiredFixture(templates[0], "Balanced layout").items,
                  );
                  setTemplate("balanced");
                  closeEdit();
                },
                overwrite: saveLayout,
              }
            : undefined,
        }
      : undefined;
  const row = (id: string, title: string, note: string | undefined) => ({
    id,
    title,
    note,
    open: () => {
      goRecord(id);
    },
  });
  const deadlines = worldSpace
    ? overviewDeadlines(localGoals, spaceId)
    : crewDeadlines;
  const bodyData: Record<WidgetKey, OverviewBody> = {
    goals: {
      type: "goals",
      day: overviewDay,
      spaces: [{ id: spaceId, name: title, href }],
      goals: goalSet
        .filter(({ status }) => status !== "Achieved" && status !== "Dropped")
        .map((goal) => ({
          key: goal.key,
          name: goal.title,
          space: spaceId,
          state: overviewGoalState(goal.status),
          owner: goal.owner,
          passed: goal.pips.filter((pip) => pip === "passed").length,
          total: goal.pips.length,
          checks: goal.pips.map((state) => ({
            state: state === "claimed" ? "says" : state,
          })),
          reason: goal.detail.replace(/\b(Nov|Dec) (?=\d)/gu, "$1\u00a0"),
        })),
      create: mayAct
        ? routePath("goals", {
            namespace: world.org.slug,
            space: spaceContext?.slug ?? spaceId,
          })
        : undefined,
      onOpen: (_title, _detail, link) => {
        const key = link?.split("/").at(-1);
        if (key) goRecord(key);
      },
    },
    waiting: {
      type: "waiting",
      reader: profile.name,
      ownCount: ownRequests.length,
      waitCount,
      verbCounts,
      blockingCount,
      oldestWait,
      others,
      question: ownQuestion,
      chatHint,
      reviewRequest: ownReview,
      actors: Object.fromEntries(
        [
          request?.asker,
          ownReview?.asker,
          ...others.map((item) => item.agent),
        ].flatMap((name) => (name ? [[name, spaceActor(name)]] : [])),
      ),
      shortcuts,
      decide: mayAct && assignment?.canAct ? decide : undefined,
      held: heldReceipt,
      undo,
      openQuestion: () => {
        setDecision(true);
      },
      hasReceipt: Boolean(answer && answer.verb !== "Withdrawn"),
    },
    agents: {
      type: "agents",
      data: {
        ...work,
        days: overviewWorkHistory(spaceId, roomTasks),
        viewer: workViewer && { id: workViewer.id, name: workViewer.name },
        seeAll: { href: href + "/tasks?view=board" },
        onOpen: (record) => {
          const task = taskTargets.get(record.id);
          if (!task?.href) return;
          const address = new URLSearchParams();
          const request = pendingTaskRequests(task).find(
            ({ id, answerer }) =>
              answerer === profile.name &&
              (task.group !== "review" || id !== taskReviewRequestId(task)),
          );
          if (request) address.set("request", request.id);
          else if (record.state === "review") {
            address.set("view", "review");
          }
          if (address.size && task.version !== undefined)
            address.set("v", String(task.version));
          setDestination(
            task.href + (address.size ? "?" + address.toString() : ""),
          );
        },
      },
    },
    results: {
      type: "results",
      data: {
        spaceId,
        today: overviewDay,
        readerId: profile.name,
        results,
        historicalArrivals,
        seeAll: {
          href: routePath("files", {
            namespace: world.org.slug,
            space: spaceContext?.slug ?? spaceId,
          }),
        },
        state:
          !results.length && catalog && Object.keys(catalog.versions).length
            ? { kind: "empty", illustration: null }
            : undefined,
      },
    },
    pinned: {
      type: "pinned",
      data: {
        context: { page: "space", spaceId, view: "overview" },
        pins,
        seeAll: {
          onClick: () => {
            openRecord("pinned");
          },
        },
      },
    },
    knowledge: {
      type: "knowledge",
      summary:
        fresh || worldSpace
          ? undefined
          : {
              entries: knowledgeNumbers.entries,
              toFix: knowledgeFixes,
              readTotal: knowledgeReads.reduce((n, r) => n + r.value, 0),
              reads: knowledgeReads,
            },
    },
    feed: {
      type: "rows",
      empty: "Nothing happened yet",
      limit: 3,
      rows: fresh
        ? []
        : overviewCards.map((card) => ({
            ...row(
              card.id,
              hasFeedAuthor(card.author) ? card.author : card.title,
              feedSummary(card),
            ),
            actor: hasFeedAuthor(card.author)
              ? spaceActor(card.author, card.person)
              : undefined,
            status: card.status
              ? { label: card.status, tone: tones[card.status] }
              : undefined,
          })),
    },
    changes: {
      type: "rows",
      empty: "Nothing new since you looked",
      count: fresh ? undefined : unseenChanges.length,
      rows: fresh
        ? []
        : unseenCards
            .filter((card) => overviewCards.includes(card))
            .slice(0, 3)
            .map((card) => row(card.id, card.title, card.time)),
    },
    deadlines: {
      type: "deadlines",
      today: overviewDay,
      viewer: profile.name,
      records: fresh ? [] : deadlines,
      rows: deadlines.map((item) =>
        row(item.id, item.title, "due" in item ? item.due : item.ends[0]),
      ),
    },
    live: {
      type: "live",
      data: {
        items: live.runs,
        viewer: liveViewer,
        scopeIds: [spaceId],
        initialNow: liveNow,
        onOpen: (item, request) => {
          const target = live.requestLinks.get(item.key);
          if (target?.id === request.id) setDestination(target.href);
        },
        seeAll: {
          onClick: () => {
            openRecord("live-tasks");
          },
        },
      },
    },
    returned: {
      type: "returned",
      data: {
        records: overviewOutcomes(
          spaceId,
          roomTasks,
          goalSet,
          baseGoals,
          spaceMembers.findings.failedChecks(spaceId),
          spaceId === "crew"
            ? crewTaskResultHistory(spaceMembers.state?.results)
            : spaceMembers.state?.results,
        ),
        seeAll: {
          href: routePath("tasks", {
            namespace: world.org.slug,
            space: spaceContext?.slug ?? spaceId,
          }),
        },
      },
    },
    spend: {
      type: "spend",
      data: {
        days: storyAgentSpendInput.days,
        records: fresh
          ? []
          : storyAgentSpendInput.records.filter(
              (record) => record.spaceId === spaceId,
            ),
        seeAll: {
          href: routePath("goals", {
            namespace: world.org.slug,
            space: spaceContext?.slug ?? spaceId,
          }),
        },
      },
    },
  };
  const recordWidgets = Object.fromEntries(
    Object.keys(widgets).map((key) => {
      const kind = key as WidgetKey;
      const { title, icon } = cardsByKey[kind];
      const homeKind = homeKinds[kind];
      const item: OverviewWidget = {
        title,
        icon,
        content: bodyData[kind],
        open: () => {
          goRecord(kind);
        },
        empty:
          fresh &&
          (kind !== "agents" ||
            (!work.records.length && !work.presence.length)) &&
          (kind !== "waiting" ||
            (!waitCount && (!answer || answer.verb === "Withdrawn"))),
        retry:
          kind === "knowledge" && failed
            ? () => {
                setFailed(false);
              }
            : undefined,
        addToHome: homeKind
          ? () => {
              addSpaceWidgetToHome(linkSession, homeKind, spaceId);
              setReceipt(title + " added to my Home");
            }
          : undefined,
      };
      return [kind, item];
    }),
  );
  const selectedGoal = goalSet.find(({ key }) => key === chosen);
  const selectedAgent = agentSet.find(({ id }) => id === chosen);
  const selectedCard = overviewCards.find(({ id }) => id === chosen);
  const selection =
    chosen &&
    (chosen in widgets || selectedGoal || selectedAgent || selectedCard);
  const choiceWidget = Object.hasOwn(widgets, chosen)
    ? cardsByKey[chosen as WidgetKey]
    : undefined;
  const shownTitle =
    selectedGoal?.title ??
    selectedAgent?.name ??
    selectedCard?.title ??
    choiceWidget?.title;
  const recordHref = selectedGoal
    ? href + "/goals/" + selectedGoal.key
    : selectedAgent
      ? worldSpace
        ? (localAgentWork.get(selectedAgent.id)?.href ?? widgetAddress.agents)
        : routePath("agent", { name: selectedAgent.id })
      : selectedCard
        ? selectedCard.href
        : chosen === "live" || chosen === "pinned"
          ? undefined
          : (widgetAddress[chosen as WidgetKey] ??
            (worldSpace ? undefined : href));
  const actionLabel = selectedGoal
    ? "View goal"
    : worldSpace && selectedAgent
      ? recordHref?.includes("/goals/")
        ? "View goal"
        : recordHref?.includes("/tasks/")
          ? "View task"
          : "View members"
      : "Open " + (shownTitle ?? "");
  const overviewState = spaceContext?.deleted ? "unknown" : addressState(state);
  const frame = sharedFrame;
  const unavailable =
    overviewState === "unknown" || overviewState === "no-access";
  const overviewSpaces = (
    inheritedReader?.signedIn && routedFrame
      ? routedFrame.spaces
      : currentSpaceFrame(linkSession, frame, spaceContext, profile.name).spaces
  ).map((space) =>
    space.id === spaceId
      ? { ...space, name: title, href, lead: mayEdit }
      : space,
  );
  const scope = {
    navigation: sampleNavigation(
      { ...frame, ...routedFrame, spaces: overviewSpaces },
      setDestination,
      mayAct,
    ),
    namespace: world.org.slug,
    spaceId,
    spaceSlug: matchRoute(href)?.params.space ?? spaceId,
  };
  const view: SpaceOverviewViewProps = {
    ...scope,
    setupCardLine,

    phone,
    phoneFooter,
    state: overviewState,
    title,
    mark: {
      icon: worldSpace
        ? worldSpace.icon === "coins"
          ? Coins
          : Wrench
        : spaceContext?.icon
          ? spaceGlyphs[spaceContext.icon]
          : Tag,
      tone: worldSpace
        ? (`tint-${String(worldSpace.tint)}` as "tint-1" | "tint-2" | "tint-3")
        : spaceContext?.color
          ? spaceColors[spaceContext.color]
          : "tint-1",
    },
    counts: state !== "loading" && (
      <span ref={countsFocus} tabIndex={-1} className={css.actor}>
        <Faces names={peopleFaces} />
        <Link href={`${href}/members`}>
          {people.length} {people.length === 1 ? "person" : "people"}
        </Link>{" "}
        ·{" "}
        <Faces
          names={agentMembers.slice(0, 3).map(({ name }) => name)}
          square
        />
        {agentMembers.length} {agentMembers.length === 1 ? "agent" : "agents"}
      </span>
    ),
    headline: spaceContext?.archived
      ? "This space is archived."
      : !fresh &&
          !worldSpace &&
          state !== "loading" &&
          reviewRequest &&
          !savedSpaceRequest(linkSession, reviewRequest)
        ? "The launch FAQ is ready to review."
        : undefined,
    notice: sampleSpaceNotice(state, {
      retry: () => {
        setRecovered(true);
      },
      recovered,
    }),
    layout: {
      items,
      editor,
      onEdit: canEdit
        ? () => {
            setEditState("edit");
          }
        : undefined,
    },
    widgets: recordWidgets,
    onDismissSetup:
      setupVisible &&
      state !== "contributor" &&
      (setupRole === "Owner" || setupRole === "Admin")
        ? () => {
            linkSession.setSetupDismissed((current) => ({
              ...current,
              [setupSpaceId]: true,
            }));
            setReceipt(`Get started is gone for everyone in ${title}.`);
          }
        : undefined,
    setup: setupVisible
      ? {
          data: { space: title, agent: "Harbor", tool: "Claude Code" },
          step,
          connected,
          joinPrompt: partnerJoinPrompt,
          goalHref: routePath("goals", {
            namespace: world.org.slug,
            space: spaceContext?.slug ?? spaceId,
          }),
          onConnect: () => {
            linkSession.setSetupConnected((current) => ({
              ...current,
              [setupReaderKey]: true,
            }));
          },
          onJoinPromptCopied: () => {
            setReceipt(joinCopiedReceipt);
            if (joinArrival.current !== undefined) return;
            joinArrival.current = window.setTimeout(() => {
              linkSession.joinPartnerAgent(profile.name);
              joinArrival.current = undefined;
              setReceipt((current) =>
                current === joinCopiedReceipt
                  ? `Harbor joined ${title}.`
                  : current,
              );
            }, 1_600);
          },
          onHide: () => {
            linkSession.setSetupHidden((current) => ({
              ...current,
              [setupReaderKey]: true,
            }));
            setReceipt("Get started is hidden.");
          },
          defaultBringYourOwnOpen:
            state === "setup-personal" || state === "setup-join",
        }
      : undefined,
    sample: ["new-space", "phone-new-space", "invite-on-setup-card"].includes(
      state,
    )
      ? {
          title: "Prepare the partner launch",
          owner: { name: profile.name, initial: profile.initial },
          health: "On track",
          checks: ["passed", "unchecked", "unchecked"],
        }
      : undefined,
    waitingLine:
      requestStates.includes(state) && !answer
        ? {
            count: 1,
            onOpen: () => {
              openRecord("waiting");
            },
          }
        : undefined,
    suggestion: suggestion && (
      <Notice>
        2 goals due in 4 weeks.{" "}
        <Button
          size="page-action"
          onClick={() => {
            addWidget("deadlines");
          }}
        >
          Add Deadlines
        </Button>{" "}
        <Button
          variant="ghost"
          size="page-action"
          onClick={() => {
            setSuggestion(false);
          }}
        >
          Dismiss
        </Button>
      </Notice>
    ),
    failedTasks:
      state === "answerable"
        ? { count: 2, href: href + "/tasks?state=failed" }
        : undefined,
    waiting:
      hasRequest &&
      request &&
      assignment?.canAct &&
      mayAct &&
      answer?.verb !== "Withdrawn"
        ? {
            request: held?.optionId
              ? {
                  ...request,
                  answerVersion: request.answerVersion ?? 1,
                  hold: {
                    state: "held",
                    optionId: held.optionId,
                    optionLabel: held.outcome.answer,
                  },
                }
              : state === "answerable"
                ? { ...request, answerVersion: request.answerVersion ?? 1 }
                : request,
            actor: (() => {
              const info = spaceActor(request.asker);
              return info.kind === "agent"
                ? {
                    name: info.agent.name,
                    bareName: request.asker,
                    harness: info.agent.harness,
                    isAgent: true,
                    tone: info.agent.tone,
                  }
                : {
                    name: info.person.name,
                    bareName: request.asker,
                    isAgent: false,
                  };
            })(),
          }
        : undefined,
    record:
      chosen === "live-tasks"
        ? {
            title: "Tasks",
            body: (
              <LiveTasksPanel
                {...scope}
                reader={profile.name}

                tasks={roomTasks}
                onOpen={(id) => {
                  goRecord(id);
                }}
                onClose={() => {
                  openRecord("");
                }}
                offline={state === "offline" && !recovered}
                onRetry={() => {
                  setRecovered(true);
                }}
              />
            ),
          }
        : selection && shownTitle
          ? {
              title: shownTitle,
              widgetKind: choiceWidget ? chosen : undefined,
              people:
                chosen === "waiting"
                  ? {
                      records: pending.map(({ record, authority }) => {
                        const task =
                          record.target.section === "tasks" &&
                          record.target.href
                            ? spaceTaskAt(
                                record.target.href,
                                authority.reader,
                                catalogRecords,
                              )?.task
                            : undefined;
                        const goalKey =
                          record.target.section === "goals"
                            ? record.target.objectKey
                            : task?.goal;
                        const person =
                          authority.assigned === profile.name
                            ? "You"
                            : authority.assigned;
                        return {
                          request: record,
                          person,
                          goal: goalSet.find(({ key }) => key === goalKey)
                            ?.title,
                          canDecide:
                            person !== "You" && mayAct && authority.canAct,
                          href:
                            (record.target.href ?? href) +
                            "?request=" +
                            encodeURIComponent(record.id),
                        };
                      }),
                      actors: Object.fromEntries(
                        pending.map(({ authority }) => [
                          authority.assigned === profile.name
                            ? "You"
                            : authority.assigned,
                          { name: authority.assigned, type: "person" as const },
                        ]),
                      ),
                      spaces: {
                        [worldSpace?.id ?? (fresh ? "partner" : "crew")]: {
                          name: title,
                          href,
                        },
                      },
                      view: {
                        group: streamGroup,
                        filters: streamFilters,
                        onGroup: (value) => {
                          if (
                            value === "Kind" ||
                            value === "Person" ||
                            value === "Goal"
                          )
                            setStreamGroup(value);
                        },
                        onFilters: setStreamFilters,
                      },
                    }
                  : undefined,
              body: selectedGoal ? (
                <p>{selectedGoal.detail}</p>
              ) : selectedAgent ? (
                <p>{localAgentWork.get(selectedAgent.id)?.title}</p>
              ) : selectedCard ? (
                <p>
                  {worldSpace
                    ? feedSummary(selectedCard)
                    : selectedCard.headline}
                </p>
              ) : undefined,
              footer: recordHref && (
                <Button
                  size="page-action"
                  variant="primary"
                  render={<a href={recordHref} />}
                >
                  {actionLabel}
                </Button>
              ),
            }
          : undefined,
    onCloseRecord: () => {
      openRecord("");
    },
    receipt:
      submitted &&
      submittedAnswer?.verb === "Answered" &&
      submittedAnswer.actor === submitted.reader &&
      submittedAnswer.answer === submitted.words
        ? `Answer sent to ${submitted.request.asker}.`
        : receipt,
  };
  if (spaceMenu.route) return spaceMenu.route;
  if (destination)
    return (
      <SpaceStoryDestination
        readerState={state}
        session={linkSession}
        href={destination}
        phone={phone}

        onBack={() => {
          setDestination(undefined);
        }}
        navigate={setDestination}
        readOnly={!mayAct && !spaceContext?.archived}
      />
    );
  return (
    <SpaceStoryLinks navigate={setDestination}>
      <SampleAppFrame
        origin={{ session: linkSession, access: pinRole, phone }}
        {...frame}
        {...currentSpaceFrame(linkSession, frame, spaceContext, profile.name)}
        {...(inheritedReader?.signedIn && routedFrame)}
        viewer={profile}

        spaceId={unavailable ? undefined : spaceId}
        section={unavailable ? undefined : "overview"}
        spaces={overviewSpaces}
        breadcrumb={
          unavailable
            ? undefined
            : {
                ancestors: [{ label: title, href }],
                current: "Overview",
              }
        }

        scrollPhoneWorkspace={phone && !unavailable}
        phoneWorkspaceFooter={
          phone && !unavailable ? <div ref={setPhoneFooter} /> : undefined
        }
        spacePageLayout={!unavailable}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        onNavigate={setDestination}
        {...(unavailable || view.state === "loading"
          ? {}
          : spaceMenu.frame(overviewSpaces, setDestination))}
        onSignOut={() => {
          setDestination(routePath("sign_in"));
        }}
      >
        {<SpaceOverviewView key={setupReaderKey} {...view} />}
        {spaceMenu.overlay}
      </SampleAppFrame>
    </SpaceStoryLinks>
  );
}

export const SpaceOverviewStory = withStoryPins(OverviewStory);
