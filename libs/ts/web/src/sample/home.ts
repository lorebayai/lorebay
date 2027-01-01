import { routePath } from "../routes";
import type { HomeKnowledgeReview } from "../views/home/home-page/knowledge-focus";
import type { HomeContributor } from "../views/home/home-page/model";
import type {
  HomeSecondaryData,
  ResultCard,
} from "../views/home/home-page/secondary";
import {
  entriesIn,
  knowledgeFolderOptions,
} from "../views/spaces/knowledge/library/model";
import type { Request } from "../views/spaces/requests/request";
import { sampleNavigation, sharedFrame } from "./frame";
import { askedByYou, requests as inboxRequests, updates } from "./inbox";
import {
  agent,
  world,
  storyAgentSpendInput,
  storyCantOpenInput,
  storyConnectedToolsHome,
  storyDoneLatelyHome,
  storyKnowledgeToReviewInput,
  storyLatestResults,
  storyLiveNowInput,
  storyMyGoals,
  storyPinnedInput,
  storyStorageInput,
} from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import { stressAgents, stressNames } from "./people";
import { knowledgeSample, projectLibrary, reviewFixture } from "./knowledge";

import { templateItems, widget } from "../views/home/home-page/catalog";
import { balance } from "../views/home/home-page/layout";
import type { HomeAgent, HomeGoal } from "../views/home/home-page/model";

export const states = {
  default: "Balanced",
  empty: "Nothing waits",
  first: "First visit",
  "first-setup": "First visit · First steps",
  viewer: "Viewer · Follow along",
  "viewer-first": "Viewer’s first visit",
  lead: "Lead goals",
  decide: "Decide",
  run: "Run agents",
  follow: "Follow along",
  edit: "Editing",
  templates: "Templates",
  gallery: "Gallery",
  resize: "Resize and filter",
  limit: "50 widgets",
  "edit-changed": "Editing · Changed on another device",
  "edit-refused": "Editing · The next save fails",
  limited: "Widgets limited to spaces",
  "page-failed": "Home failed to load",
  failed: "Widget failed",
  slow: "Slow widget",
  stale: "Stale widget",
  "waiting-failed": "Waiting on you · Failed",
  "waiting-stale": "Waiting on you · Stale",
  "goals-failed": "My goals · Failed",
  "goals-stale": "My goals · Stale",
  "sentence-risk": "Sentence · At risk",
  "sentence-clear": "Sentence · On track",
  "sentence-many": "Sentence · Two off track",
  "sentence-rtl": "Sentence · Long Arabic goal",
  "answered-first": "Question · Answered elsewhere",
  "unknown-address": "Address · Unknown",
  "forbidden-address": "Address · No access",
  "cant-open": "Can’t open",
  "left-space": "Left a space",
  "cant-show": "A widget that can’t be shown",
  "no-space": "No space yet · Browse",
  "ask-owner": "No space yet · Ask an owner",
  "ask-long-name": "No space yet · Ask an owner with a long name",
  "personal-empty": "Personal namespace · No space",
  "connect-ai": "No space yet · Connect your AI",
  "connect-ai-org": "No space yet · Connect your AI to an organization",
  "connect-ai-space": "Connect your AI with a space",
  invited: "Invitation waiting",
  "invited-personal": "No space yet · Invitation waiting",
  "invited-connected": "No space yet · Codex connected, invitation waiting",

  suggested: "Suggested template",
  "suggested-widget": "Suggested widget",
  "worst-case": "Worst case",
  offline: "Offline",
  "offline-populated": "Offline · Last view",
  "knowledge-batches": "Knowledge to review · Same-space batches",
  "knowledge-batches-resolved": "Knowledge to review · One batch resolved",
  loading: "Loading",
  "request-review": "Focused · result review",
  "knowledge-review": "Focused · Knowledge review",
  phone: "Phone",
  "goal-prompt": "My goals · Copy a prompt",
  "changes-by-goal": "Since you looked · By goal in a space",
};

export const spaces = sharedFrame.spaces;
const spaceHref = (id: string) =>
  spaces.find((space) => space.id === id)?.href ??
  routePath("namespace", { namespace: world.org.slug });

const crewFaqTitle = "Crew FAQ and emails";

const sampleAgent = (name: string) =>
  world.agents.find((agent) => agent.name === name);
// Sample agents are listed by name, so a name stands for the ID here.
const withAsker = (request: Request): Request => ({
  ...request,
  askerId: request.asker,
  askerHarness: sampleAgent(request.asker)?.harness,
});
export const requests: readonly Request[] = inboxRequests
  .filter(({ id }) => ["R-31", "R-34", "R-35"].includes(id))
  .map((request: Request) => {
    if (request.target.objectKey !== "T-19") return request;
    return {
      ...request,
      target: { ...request.target, title: crewFaqTitle },
      result: request.result && { ...request.result, name: crewFaqTitle },
    };
  })
  .map(withAsker);

const currentGoals: readonly HomeGoal[] = ["G-1", "G-2", "G-5"].flatMap((key) =>
  world.goals.filter((goal) => goal.key === key),
);
const ownedGoals = currentGoals.filter(({ key }) => key !== "G-5");
const [sampleCrewGoal] = ownedGoals;
const [crewQuestion] = requests;
if (!sampleCrewGoal || !crewQuestion)
  throw new Error("Missing Rowanfield Home records");
const crewGoal: HomeGoal = sampleCrewGoal;

const homeStorage = {
  ...storyStorageInput,
  breakdowns: [
    ...storyStorageInput.breakdowns,
    {
      spaceIds: ["crew"],
      label: crewGoal.name,
      totalGb: 53,
      parts: [
        { id: "current", label: "Current files here", gb: 36 },
        { id: "versions", label: "Older versions here", gb: 12 },
        { id: "evidence", label: "Evidence copies here", gb: 5 },
        { id: "other", label: "Other spaces", gb: 147 },
      ],
    },
  ],
  goalBreakdowns: [
    {
      spaceIds: ["crew"],
      label: crewGoal.name,
      totalGb: 53,
      parts: [
        { id: crewGoal.key, label: crewGoal.name, gb: 26 },
        { id: "G-5", label: "Crew launch webinar", gb: 16 },
        { id: "unassigned", label: "Files outside a goal", gb: 11 },
        { id: "other", label: "Other spaces", gb: 147 },
      ],
    },
  ],
} satisfies NonNullable<HomeSecondaryData["storage"]>;
export const stressRequests: readonly Request[] = [
  {
    ...crewQuestion,
    who: stressNames[1],
    question:
      "Can I use the Crew Rule as written in the launch FAQ for Field Operations, International Dispatch and Customer Enablement?",
    options: [
      {
        id: "use-rule",
        label:
          "Use the Rule as written in every Field Operations, International Dispatch and Customer Enablement guide",
        recommended: true,
      },
      {
        id: "add-example",
        label:
          "Add a support example for the crew that covers multiple operating regions",
      },
    ],
  },
  ...requests.slice(1),
  ...Array.from({ length: 35 }, (_, index) => {
    const source = requests[index % requests.length] ?? crewQuestion;
    return {
      ...source,
      id: `R-${String(100 + index)}`,
      target: {
        ...source.target,
        title: stressNames[index % stressNames.length] ?? stressNames[0],
      },
      minutes: 1610 + index * 30,
      age: formats("en").age(1610 + index * 30),
      due: source.due === undefined ? undefined : source.due + index + 1,
    };
  }),
];
const stressGoals: readonly HomeGoal[] = [
  ...ownedGoals,
  ...Array.from({ length: 22 }, (_, index) => ({
    ...(ownedGoals[index % ownedGoals.length] ?? crewGoal),
    key: `G-${String(100 + index)}`,
    name: stressNames[index % stressNames.length] ?? stressNames[0],
    state: index % 3 ? "on" : "risk",
  })),
];

const quill = agent("Quill");
const harbor = agent("Harbor");
const lark = agent("Lark");
if (!lark || !quill || !harbor) throw new Error("Missing Rowanfield agents");
const larkWork = {
  title: "Check launch assets",
  update: "Checking the launch checklist",
  step: 4,
  total: 7,
};
const myAgents: readonly HomeAgent[] = [
  {
    ...quill,
    state: "Waiting",
    requestId: crewQuestion.id,
    task: {
      title: "Launch FAQ",
      update: "Waiting on your answer",
      step: 2,
      total: 4,
    },
    spendLabel: "No spend reported today",
  },
  {
    ...lark,
    state: "Working",
    task: larkWork,
    spendLabel: "No spend reported today",
  },
  {
    ...harbor,
    state: "Working",
    task: {
      title: "Update the support answers",
      update: "Drafting support answers",
      step: 3,
      total: 5,
    },
    spendLabel: "No spend reported today",
  },
];
export const larkQuestion: Request = withAsker({
  ...crewQuestion,
  id: "home-lark-checklist",
  asker: "Lark",
  question: "Does this launch checklist cover the Help Center update?",
  target: {
    spaceId: "crew",
    section: "goals",
    title: "Crew launch",
    objectKey: "G-1",
    href: `${spaceHref("crew")}/goals/G-1`,
  },
  meanwhile: "Checking the launch assets.",
  options: [
    {
      id: "covers-it",
      label: "Use the checklist as written",
      recommended: true,
    },
    { id: "add-help", label: "Add the Help Center update" },
  ],
});
const waitingLark: readonly HomeAgent[] = [
  { ...lark, state: "Waiting", requestId: larkQuestion.id, task: larkWork },
];
const changes = [
  { space: "crew", parts: [3, 4, 2, 1, 0] },
  { space: "research", parts: [1, 3, 1, 0, 1] },
  { space: "ops", parts: [2, 1, 0, 2, 1] },
] as const;

const viewerChanges = changes.filter(({ space }) => space !== "ops");
const followedGoals = currentGoals.filter(({ key }) => key === "G-1");

const noActionStates = [
  "empty",
  "first",
  "first-setup",
  "viewer",
  "viewer-first",
  "follow",
  "no-space",
  "ask-owner",
  "ask-long-name",
  "personal-empty",
  "connect-ai",
  "connect-ai-org",
  "invited-personal",
  "invited-connected",
  "loading",
];
export const initialEdit = [
  "edit",
  "edit-changed",
  "edit-refused",
  "templates",
  "gallery",
  "resize",
  "limit",
];
const firstVisits = ["first", "first-setup", "viewer-first"];

export function startLayout(state: string) {
  const id = ["viewer", "viewer-first"].includes(state) ? "follow" : state;
  const template =
    templateItems.find((item) => item.id === id) ?? templateItems[0];
  if (!template) throw new Error("Home has no templates");
  let items = [...template.items];

  if (state === "first") {
    items = [
      widget("changes", "S"),
      ...items.filter(
        (item) => !["changes", "goals", "waiting"].includes(item.kind),
      ),
    ];
  } else if (state === "connect-ai-space") {
    // The card takes this widget's place.
    items = [widget("start", "M"), ...items];
  } else if (state === "limit") {
    items = [
      ...items,
      ...Array.from({ length: 50 - items.length }, (_, index) =>
        widget(index % 2 ? "results" : "week", "S", `added-${String(index)}`),
      ),
    ];
  } else if (state === "resize") {
    items = [...items, widget("week", "S")].map((item) =>
      item.kind === "week" ? { ...item, space: "crew", scope: ["crew"] } : item,
    );
  } else if (state === "limited") {
    items = [...items, widget("changes", "S")].map((item) =>
      item.kind === "goals"
        ? { ...item, scope: ["ops"] }
        : item.kind === "changes"
          ? { ...item, scope: ["crew", "research", "ops"] }
          : item,
    );
  } else if (state === "cant-show") {
    items = [...items, { id: "unfilled", kind: "unfilled", size: "S" }];
  } else if (state === "left-space") {
    items = items.map((item) =>
      item.kind === "results"
        ? { ...item, space: "ops", scope: ["ops"] }
        : item,
    );
  } else if (state === "cant-open") {
    items = items.map((item) =>
      item.kind === "results" ? widget("cant-open", item.size) : item,
    );
  }
  if (
    template.id === "balanced" &&
    !["first", "first-setup", "limit"].includes(state)
  ) {
    items = balance(items);
  }
  return {
    id: template.id,
    items,
    trackTemplate:
      state === "first"
        ? ("first" as const)
        : state === "first-setup"
          ? ("setup" as const)
          : undefined,
  };
}

export function sampleHomeData(state: keyof typeof states) {
  const viewer = state === "viewer" || state === "viewer-first";
  const firstVisit = firstVisits.includes(state);
  const knowledgeBatches =
    state === "knowledge-batches" || state === "knowledge-batches-resolved";
  const layout = startLayout(state);
  if (state === "changes-by-goal") {
    layout.items = [...layout.items, widget("changes", "S")].flatMap((item) =>
      item.kind === "changes"
        ? [
            item,
            {
              ...widget("changes", "S", "changes-in-crew"),
              subjectSpaceId: "crew",
            },
          ]
        : [item],
    );
  } else if (knowledgeBatches) {
    layout.items = [{ ...widget("knowledge", "L"), scope: ["crew"] }];
  } else if (state === "offline-populated") {
    layout.items = [
      widget("spend", "M"),
      widget("knowledge", "M"),
      { ...widget("tools", "M"), scope: ["research", "ops"] },
    ];
  }
  const noSpace = [
    "no-space",
    "ask-owner",
    "ask-long-name",
    "personal-empty",
    "connect-ai",
    "connect-ai-org",
    "invited-personal",
    "invited-connected",
  ].includes(state);
  const accessibleSpaces = spaces
    .filter(
      ({ id }) =>
        !noSpace && (!(state === "left-space" || viewer) || id !== "ops"),
    )
    .map((space) => ({
      ...space,
      ...world.spaces.find(({ id }) => id === space.id),
      ...(state === "limited" &&
        space.id === "ops" && {
          name: "Field Operations and Customer Enablement",
        }),
    }));
  const baseRequests = noActionStates.includes(state)
    ? []
    : state === "worst-case"
      ? stressRequests
      : state === "run"
        ? [larkQuestion]
        : state === "lead"
          ? requests.filter(({ id }) => id !== "R-35")
          : state === "default"
            ? requests.map((req, idx) =>
                idx === 0
                  ? { ...req, answerVersion: req.answerVersion ?? 1 }
                  : req,
              )
            : requests;
  const goals: readonly HomeGoal[] =
    state === "goal-prompt"
      ? [
          {
            key: "G-71",
            name: "Review regional support hours",
            space: "crew",
            state: "noagent",
            passed: 0,
            total: 2,
          },
          ...ownedGoals,
        ]
      : state === "sentence-rtl"
        ? [
            {
              ...crewGoal,
              name: "إطلاق خدمة الجدولة وإدارة عمليات الدعم الميداني للعملاء",
            },
          ]
        : state === "worst-case"
          ? stressGoals
          : viewer
            ? followedGoals
            : firstVisit || state === "run" || state === "follow"
              ? []
              : state === "lead"
                ? ownedGoals.slice(0, 1)
                : state === "sentence-risk"
                  ? ownedGoals.map((goal) => ({
                      ...goal,
                      state: goal.state === "off" ? "risk" : goal.state,
                    }))
                  : state === "sentence-clear"
                    ? ownedGoals.map((goal) => ({ ...goal, state: "on" }))
                    : state === "sentence-many"
                      ? ownedGoals.map((goal) => ({ ...goal, state: "off" }))
                      : state === "default"
                        ? currentGoals
                        : ownedGoals;
  const recentChanges = (
    firstVisit ? [] : viewer || state === "left-space" ? viewerChanges : changes
  ).map((change) => ({ ...change, people: readersFor(change.space) }));
  return {
    layout,
    viewer,
    firstVisit,
    spaces: accessibleSpaces,
    requests: (knowledgeBatches
      ? [
          ...baseRequests.filter(
            ({ id }) => state !== "knowledge-batches-resolved" || id !== "R-34",
          ),
          { ...crewClaimsRequest, age: "1 h", minutes: 60 },
        ]
      : baseRequests
    ).filter((request) =>
      accessibleSpaces.some(({ id }) => id === request.target.spaceId),
    ),
    goals: goals.map(withGoalDetails),
    currentGoals: currentGoals.map(withGoalDetails),
    changes: recentChanges,
    changesByGoal: state === "changes-by-goal" ? crewChangesByGoal : undefined,
    knowledgeBatches,
    widgets:
      state === "first-setup"
        ? {
            ...homeWidgets,
            allGoals: [],
            latestResults: [],
            accepted: [],
            done: { ...homeWidgets.done, goals: [], weeks: [] },
          }
        : knowledgeBatches
          ? sameSpaceKnowledgeWidgets
          : homeWidgets,
    agents:
      // No tool is connected, so none of theirs works.
      state === "connect-ai-space" || state === "first-setup"
        ? []
        : state === "worst-case"
          ? stressAgents
          : state === "run"
            ? waitingLark
            : myAgents,
  };
}

export const contributors: Readonly<Record<string, HomeContributor>> =
  Object.fromEntries<HomeContributor>([
    ...[world.me, ...world.people].map(
      ({ name, initial }) => [name, { name, initial }] as const,
    ),
    ...world.agents.map(
      ({ name, tint, harness }) => [name, { name, tint, harness }] as const,
    ),
  ]);

function readersFor(id: string) {
  return Array.from(
    new Set([
      ...updates.filter(({ space }) => space === id).map(({ actor }) => actor),
      ...requests
        .filter(({ target }) => target.spaceId === id)
        .map(({ asker }) => asker),
    ]),
  )
    .flatMap((name) => (name ? (contributors[name] ?? []) : []))
    .slice(0, 3);
}

function withGoalDetails(goal: HomeGoal): HomeGoal {
  const fixture = storyMyGoals.find(
    ({ id }) => id === `${goal.space}-${goal.key}`,
  );
  return {
    ...goal,
    due: goal.due
      ? new Date(
          /^\d{4}-\d{2}-\d{2}$/.test(goal.due)
            ? goal.due
            : `${goal.due}, 2026 UTC`,
        )
          .toISOString()
          .slice(0, 10)
      : undefined,
    reason: fixture?.health === goal.state ? fixture.reason : undefined,
    history: fixture?.history,
    joinPrompt:
      !goal.agent && goal.state !== "achieved"
        ? `Open ${goal.name} at https://lorebay.example.com${spaceHref(goal.space)}/goals/${goal.key}. Help me work toward its checks with the access already granted to you.`
        : undefined,
  };
}

function coverFor(kind: string): ResultCard["cover"] {
  if (/csv|sheet|xlsx/i.test(kind)) return "grid";
  if (/deck|presentation|slide|odp|ppt/i.test(kind)) return "slide";
  if (/email|mail/i.test(kind)) return "letter";
  return "page";
}

const [delivery] = updates;
if (!delivery) throw new Error("Missing the Crew result in the Inbox cast");
const scheduleAcceptance = updates.find(({ id }) => id === "verdict");
const scheduleTask = world.tasks.find(({ key }) => key === "T-22");
const scheduleGoal =
  scheduleTask && "goal" in scheduleTask
    ? world.goals.find(({ name }) => name === scheduleTask.goal)
    : undefined;
const storiesRun = world.tasks.find(({ key }) => key === "T-47");
const storyGoal = world.goals.find(({ key }) => key === "G-2");
const today = "2026-11-25";
const asOf = Date.parse(`${today}T12:00:00Z`);
const launchRun = storyLiveNowInput(asOf).items.find(
  ({ key }) => key === "G-1",
);
const recentResults: readonly ResultCard[] = [
  {
    id: "T-19",
    title: crewFaqTitle,
    agent: delivery.actor ?? "Harbor",
    agentId: delivery.actor ?? "Harbor",
    harness: sampleAgent(delivery.actor ?? "Harbor")?.harness,
    spaceId: "crew",
    href: `${spaceHref("crew")}/files?view=all&task=T-19`,
    cover: "letter",
    preview: {
      kind: "md",
      head: "Crew FAQ",
      lines: [
        "Does Crew include phone support?",
        "Plans with 25 users stay on Crew; 26 or more move to Fleet.",
        "Replies go out from support@rowanfield.example.",
      ],
    },
    state: "to-review",
    age: formats("en").age(delivery.minutes),
    ageMinutes: 0,
    reviewer: true,
    goal: "Crew launch",
    file: "crew-faq.md, launch-email.md and fleet-email.md",
    version: "all v2",
  },
  ...storyLatestResults
    .filter(({ id }) => id !== "T-19")
    .map((record): ResultCard => ({
      id: record.id,
      title: record.title,
      agent: record.agent.name,
      agentId: record.agent.name,
      harness: sampleAgent(record.agent.name)?.harness,
      spaceId: record.space.id,
      href: record.href,
      state: record.review,
      age: record.age,
      ageMinutes: record.ageMinutes,
      cover: coverFor(record.file.kind),
      preview: record.file.preview,
      goal: record.goal,
      file: record.file.name,
    })),
];

export const homeWidgets: HomeSecondaryData = {
  today,
  asOf,
  allGoals: world.goals.map(withGoalDetails),
  galleryRequests: requests,
  latestResults: recentResults,
  reviewedResultId: "T-19",
  askedByYou,
  feed: updates.map((item) => ({
    ...item,
    ...(item.id === "result" && { object: crewFaqTitle }),
    byId: item.by,
    byHarness: item.by ? sampleAgent(item.by)?.harness : undefined,
  })),
  live: [
    ...(launchRun
      ? [
          {
            key: launchRun.key,
            title: launchRun.title,
            spaceId: launchRun.spaceId,
            agent: launchRun.agent.name,
            headline: launchRun.headline,
            age: formats("en").age((asOf - launchRun.reportedAt) / 60_000),
            sponsor: launchRun.agent.sponsor?.name,
            viewers: launchRun.viewers?.map(({ name }) => name) ?? [],
            chapters: launchRun.tally?.chapters.length,
            tasks: launchRun.kind === "goal" ? launchRun.tasks : [],
            requestId: "R-31",
            href: `${spaceHref(launchRun.spaceId)}/goals/${launchRun.key}/live?request=R-31`,
            reportedAt: launchRun.reportedAt,
          },
        ]
      : []),
    ...(storiesRun && storyGoal
      ? [
          {
            key: storyGoal.key,
            title: storyGoal.name,
            spaceId: storyGoal.space,
            agent: storiesRun.agent,
            headline: storiesRun.now,
            age: storiesRun.age,
            sponsor: agent(storiesRun.agent)?.sponsor,
            viewers: [],
            tasks: [{ key: storiesRun.key, title: storiesRun.title }],
            href: `${spaceHref(storyGoal.space)}/goals/${storyGoal.key}/live`,
            reportedAt: 0,
          },
        ]
      : []),
  ],
  spendDays: storyAgentSpendInput.days,
  spendBudgets: storyAgentSpendInput.budgets,
  spend: world.agents
    .filter(
      (identity) =>
        identity.sponsor === world.me.name ||
        ["Harbor", "Lark", "Quill"].includes(identity.name),
    )
    .map((identity) => ({
      name: identity.name,
      id: identity.id,
      space: identity.space,
      vendor: identity.vendor,
      goalNames: world.goals
        .filter(
          (goal) =>
            goal.agent === identity.name && goal.space === identity.space,
        )
        .map(({ name }) => name),
      record: storyAgentSpendInput.records.find(({ id }) => id === identity.id),
      visible: identity.sponsor === world.me.name,
    })),
  done: storyDoneLatelyHome,
  accepted:
    scheduleAcceptance?.object &&
    scheduleAcceptance.actor &&
    scheduleAcceptance.href
      ? [
          {
            ...scheduleAcceptance,
            object: scheduleAcceptance.object,
            actor: scheduleAcceptance.actor,
            href: scheduleAcceptance.href,
            readerOwnsGoal: scheduleGoal?.owner === world.me.name,
          },
        ]
      : [],
  decidedResult:
    delivery.actor && delivery.href
      ? {
          ...delivery,
          object: crewFaqTitle,
          actor: delivery.actor,
          href: delivery.href,
        }
      : undefined,
  knowledge: {
    ...storyKnowledgeToReviewInput,
    batches: storyKnowledgeToReviewInput.batches.map((batch) =>
      batch.id === "quill-crew-plan-limits"
        ? { ...batch, requestId: "R-34" }
        : batch,
    ),
  },
  pinned: { pins: storyPinnedInput.pins },
  tools: storyConnectedToolsHome.records,
  inaccessible: storyCantOpenInput.links,
  storage: homeStorage,
};

const knowledgeReview = reviewFixture("review-unread");
const knowledgeLibrary = knowledgeSample("default");
const crewClaims = knowledgeReview.queue.find(({ id }) => id === "R-15");
const crewBatch = homeWidgets.knowledge.batches.find(
  ({ requestId }) => requestId === "R-34",
);
const phoneSupport = entriesIn(knowledgeLibrary.root).find(
  ({ id }) => id === "phone-support-hours",
);
if (!crewClaims || !crewBatch || !phoneSupport)
  throw new Error("Missing same-space Knowledge review fixtures");
const crewClaimsRequest: Request = withAsker({
  id: crewClaims.id,
  kind: "Review",
  asker: crewClaims.agent,
  age: crewClaims.age,
  minutes: crewClaims.hours * 60,
  question: `Review ${crewClaims.title}.`,
  target: {
    spaceId: crewBatch.space.id,
    section: "knowledge",
    title: crewClaims.title,
    href: `${spaceHref(crewBatch.space.id)}/knowledge/crew-plan-claims`,
  },
  changes: crewClaims.changes,
});
const sameSpaceKnowledgeWidgets: HomeSecondaryData = {
  ...homeWidgets,
  galleryRequests: [
    ...homeWidgets.galleryRequests.filter(
      ({ id }) => id !== crewBatch.requestId,
    ),
    crewClaimsRequest,
  ],
  knowledge: {
    ...homeWidgets.knowledge,
    batches: [
      crewBatch,
      {
        ...crewBatch,
        id: "quill-crew-plan-claims",
        requestId: crewClaimsRequest.id,
        changeCount: 2,
        age: crewClaimsRequest.age,
        ageMinutes: crewClaimsRequest.minutes,
        entryTitles: [crewClaims.title],
      },
      {
        ...crewBatch,
        id: "phone-support-hours",
        requestId: undefined,
        changeCount: 2,
        age: "2 h",
        ageMinutes: 120,
        entryTitles: [phoneSupport.name],
      },
    ],
  },
};
const knowledgeRequest = requests.find(({ id }) => id === "R-34");
const phoneSupportWording = knowledgeRequest?.changes?.find(
  ({ id }) => id === "phone-support",
);
const reviewProposal = knowledgeReview.queue.find(({ id }) => id === "R-34");
const proposal = reviewProposal && {
  ...reviewProposal,
  changes: reviewProposal.changes.map((change) =>
    change.id === "r34-phone"
      ? {
          ...change,
          before: phoneSupportWording?.before ?? change.before,
          after: phoneSupportWording?.after ?? change.after,
          kind: "rule" as const,
        }
      : change,
  ),
};
const homeProposals = knowledgeReview.queue.map((item) =>
  item.id === proposal?.id ? proposal : item,
);
const crewSpace = spaces.find(({ id }) => id === "crew");

export const homeKnowledgeReviews: Readonly<
  Record<string, Omit<HomeKnowledgeReview, "onDecisions" | "decisions">>
> =
  proposal && crewSpace
    ? {
        [proposal.id]: {
          proposal,
          opening: { viewed: [] },
          ruleSnapshot: knowledgeRequest && {
            proposal: proposal.id,
            agent: { name: proposal.agent, harness: proposal.harness },
            revision: "1",
            claim: knowledgeRequest.question,
          },
          context: {
            navigation: sampleNavigation(sharedFrame),
            space: { name: crewSpace.name, href: crewSpace.href },
            folderName:
              knowledgeLibrary.root.folders.find(
                ({ id }) => id === proposal.folder,
              )?.name ?? "Knowledge",
            reviewer: {
              kind: "person",
              name: world.me.name,
              initials: world.me.initial,
            },
            entries: entriesIn(knowledgeLibrary.root),
            folders: knowledgeFolderOptions(
              knowledgeLibrary.root,
              formats("en").compare,
            ),
            baseHref: `${crewSpace.href}/knowledge`,
            preview: (_proposal, decisions) =>
              projectLibrary(knowledgeLibrary.root, homeProposals, decisions),
            ruleLimit: { max: 10000, used: knowledgeLibrary.ruleUse * 100 },
          },
        },
      }
    : {};

const crewChangesByGoal = [
  { key: "G-1", parts: [3, 3, 2, 1, 0] as const },
  { key: "G-4", parts: [0, 1, 0, 0, 0] as const },
].flatMap(({ key, parts }) => {
  const goal = world.goals.find((candidate) => candidate.key === key);
  if (!goal) return [];
  return [
    {
      space: goal.space,
      goal: {
        key,
        name: goal.name,
        href: `${spaceHref(goal.space)}/goals/${key}`,
      },
      parts,
      people: readersFor(goal.space),
    },
  ];
});
