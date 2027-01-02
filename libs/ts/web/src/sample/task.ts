import { formats } from "@lorebay/ui/format";
import { routePath } from "../routes";
import { alsoRequest, octoberPrintGate, requests } from "./inbox";
import { world } from "@lorebay/ui/story-data";
import type {
  CanceledContent,
  DeliveredContent,
  FailedContent,
  NowContent,
  PlannedContent,
} from "../views/spaces/tasks/task-page/views";
import type { TaskPageViewProps } from "../views/spaces/tasks/task-page/task-page-view";
import type { EarlierVerdict } from "../views/spaces/tasks/task-page/use-task";
import type { Scene, TaskActor } from "../views/spaces/tasks/task-page/model";
import {
  confidence,
  review,
  deadEnd,
  firstReturn,
  decisions,
  manyTested,
  nextAsk,
  nextStep,
  otherNote,
  scenes,
  secondReturn,
  supportMacrosHeadline,
  tested,
  worstCase,
} from "./task-rows";
import { launchWeek, planSheet, requested } from "./task-documents";
import {
  fileStates,
  fromDoc,
  readDocument,
  recordsFor,
  withPreview,
  type FileState,
} from "./task-files";
import { taskAddress, taskShortLink } from "./task-address";
import { requiredFixture } from "./required-fixture";
import { servedContent, servedScenes, servedSample } from "./task-served";
import { withTools } from "./task-tools";
import { goalAddress, notInForceGoal } from "./space-goals";
import {
  resultHistory,
  failedHistory,
  canceledHistory,
  deliveredHistory,
} from "./task-history";

const actors = [...world.people, world.me];
const taskActors = Object.fromEntries<TaskActor>([
  ...actors.map(
    (person) => [person.name, { initials: person.initial }] as const,
  ),
  ...world.agents.map(
    (agent) =>
      [
        agent.name,
        {
          initials: Array.from(agent.name)[0],
          agent: true,
          tint: agent.tint,
        },
      ] as const,
  ),
]);

const comments = [
  {
    author: "Priya Nair",
    date: "Nov 24",
    words: "The user limit now matches the plan sheet.",
  },
  {
    author: "Elena Ortiz",
    date: "Nov 25",
    words: "Keep the same words in the launch email.",
  },
];

const returning = {
  ...scenes.returned,
  statusBy: secondReturn.who,
  verdictChannel: secondReturn.channel,
  why: secondReturn.words,
};

const agentHarness = (name: string) =>
  world.agents.find((agent) => agent.name === name)?.harness;
const spaceName = (id: string) =>
  world.spaces.find((space) => space.id === id)?.name;

function approvalScene(request: typeof alsoRequest, gated: boolean): Scene {
  const { target } = request;
  const term = (name: string) =>
    request.approval?.values.find((row) => row.name === name)?.value;
  const payee = request.payee ?? term("Payee");
  const amount = request.amount ?? term("Amount");
  const approvalPeriod = request.approvalPeriod ?? term("Period");
  const goal = target.objectKey;
  if (!payee || !amount || !approvalPeriod || !goal)
    throw new Error("Missing terms for task approval fixture");
  const gate = gated ? `G-3 · Ask before: '${octoberPrintGate}'` : undefined;
  const viewer = gated ? "Elena Ortiz" : "Dana Brooks";
  const version = 1;
  const bound = { version };
  return {
    ...scenes.waiting,
    id: gated ? "T-87" : "T-88",
    key: gated ? "T-87" : "T-88",
    title: gated ? "October print order" : "November handouts",
    viewer,
    agent: request.asker,
    sponsor: scenes.waiting.sponsor,
    why: "Waiting on you for approval",
    facts: [
      {
        id: "goal",
        label: "Goal",
        value: target.title,
        href: target.href,
        figure: "off",
      },
      {
        id: "agent",
        label: "Agent",
        value: request.asker,
        who: request.asker,
        harness: agentHarness(request.asker),
      },
    ],
    ask: {
      taskId: gated ? "T-87" : "T-88",
      spaceId: "crew",
      id: request.id,
      version,
      kind: "approval",
      who: request.asker,
      harness: agentHarness(request.asker),
      verb: "asks",
      age: request.age,
      title: request.question,
      short: `Pay ${payee}`,
      act: "Open approval",
      answerer: viewer,
      approval: {
        amount,
        payee,
        period: approvalPeriod,
        goal: "",
        goalHref: "",
        gate,
        effect: `${request.asker} can send the ${gated ? "October print order" : "November handout order"}.`,
        ...(gated
          ? { stepUpHref: routePath("request_link", { token: request.id }) }
          : {}),
        decisions: [
          {
            operation: "approve_request",
            label: `Approve ${amount} to ${payee}`,
            bound,
            required_parts: [],
            requires_step_up: gated,
            channel_limit: "step_up_or_web",
          },
          {
            operation: "decline_request",
            label: `Decline ${amount} to ${payee}`,
            bound,
            required_parts: [],
            requires_step_up: false,
            channel_limit: "step_up_or_web",
          },
        ],
      },
    },
  };
}

const printOrder = requests.find(({ id }) => id === "R-33");
if (!printOrder) throw new Error("Missing the October print order fixture");

const baseVariants = {
  "review-v1": {
    ...scenes.review,
    headline:
      "The draft FAQ and both launch emails are ready for a first review.",
    why: "Harbor says “The draft FAQ and both launch emails are ready for a first review.”",
    ask: { ...review, id: "review-v1" },
  },
  "earlier-version": {
    ...scenes.review,
    headline:
      "The draft FAQ and both launch emails are ready for a first review.",
    why: "Harbor says “The draft FAQ and both launch emails are ready for a first review.”",
    ask: { ...review, id: "review-earlier" },
  },
  "files-first": {
    ...scenes.review,
    headline: "The FAQ covers plan limits and support for the help center.",
    why: "Harbor says “The FAQ covers plan limits and support for the help center.”",
    ask: {
      ...review,
      title: "Check the user limit in answer 4 before support uses it.",
      short: "Check answer 4",
    },
    comments: 0,
  },
  "files-none": {
    ...scenes.review,
    id: "T-44",
    spaceId: "crew",
    key: "T-44",
    title: "Merge discount rules",
    agent: "Quill",
    sponsor: "Priya Nair",
    headline: "Merged the discount rules into one rule.",
    why: "Quill says “Merged the discount rules into one rule.”",
    tone: "ok",
    status: "delivered",
    word: "Done",
    facts: [
      scenes.waiting.facts[0] ?? {
        id: "goal",
        label: "Goal",
        value: "Crew launch",
      },
      { id: "agent", label: "Agent", value: "Quill", who: "Quill" },
    ],
    ask: undefined,
    comments: 0,
  },
  "may-not-accept": {
    ...scenes.review,
    viewer: "Miles Carter",
    role: "contributor",
  },
  "accepted-others": {
    ...scenes.review,
    viewer: "Miles Carter",
    status: "accepted",
    word: "Accepted",
    tone: "ok",
    statusBy: "Elena Ortiz",
    why: "Elena, Nov 24",
    verdictChannel: "on the web",
    ask: undefined,
  },
  returned: returning,
  "files-person-added": scenes.delivered,
  "files-returned": returning,
  "returned-other": { ...returning, viewer: "Elena Ortiz", ask: undefined },
  "returned-agent-gone": {
    ...returning,
    viewer: "Elena Ortiz",
    agentGone: true,
    nextAttemptPrompt: `${returning.ask.prompt.text} Reason: ${secondReturn.words}`,
    ask: undefined,
  },
  "changes-agent-gone": { ...scenes.review, agentGone: true },
  "compact-verdict": scenes.review,
  "compact-verdict-gone": { ...scenes.review, agentGone: true },
  "ask-for-review": scenes.delivered,
  "panel-working": scenes.working,
  "working-steps": {
    ...scenes.working,
    id: "T-41",
    spaceId: "ops",
    key: "T-41",
    title: "Refunds batch 3",
    space: "ops",
    spaceName: spaceName("ops"),
    why: "Updated 4 min ago",
    facts: [
      scenes.working.facts[1] ?? {
        id: "agent",
        label: "Agent",
        value: "Harbor",
        who: "Harbor",
      },
    ],
  },
  "working-quiet": {
    ...scenes.working,
    id: "T-46",
    spaceId: "ops",
    key: "T-46",
    title: "Support macros",
    space: "ops",
    spaceName: spaceName("ops"),
    viewer: "Miles Carter",
    agent: "Tide",
    tone: "quiet",
    word: "Quiet for 6 h",
    why: "",
    facts: [
      {
        id: "agent",
        label: "Agent",
        value: "Tide",
        who: "Tide",
        harness: agentHarness("Tide"),
      },
    ],
  },
  waiting: scenes.waiting,
  "waiting-answer": scenes.waiting,
  gate: approvalScene(printOrder, true),
  "gate-step-up": approvalScene(printOrder, true),
  approval: approvalScene(alsoRequest, false),
  "relayed-verdict": {
    ...returning,
    viewer: "Elena Ortiz",
    statusBy: "Elena Ortiz",
    standingVerdictId: "verdict-relayed-standing",
    why: "Link the plan sheet from answer 9, so support can show where it says Fleet only.",
    verdictChannel: "in chat, relayed by Lark (ChatGPT)",
    verdictRelayBy: "Elena Ortiz",
    verdictRelayQuote: "Link the plan sheet from answer 9 first.",
    ask: undefined,
  },
  suggest: scenes.working,
  canceled: {
    id: "T-33",
    spaceId: "crew",
    kind: "canceled",
    word: "Canceled",
    tone: "quiet",
    why: "Priya Nair canceled it on Nov 24",
    statusBy: "Priya Nair",
    key: "T-33",
    title: "Partner one-pager",
    space: "crew",
    spaceName: spaceName("crew"),
    viewer: "Elena Ortiz",
    agent: "Quill",
    sponsor: "Priya Nair",
    comments: 0,
    facts: [
      {
        id: "agent",
        label: "Agent",
        value: "Quill",
        who: "Quill",
        harness: agentHarness("Quill"),
      },
    ],
  },
} satisfies Record<string, Scene>;
const relayScene = baseVariants["relayed-verdict"];
const relayPerson = world.people.find(({ id }) => id === "elena");
const otherReader = world.people.find(({ id }) => id === "miles") ?? world.me;
const takenBackBy = {
  id: relayPerson?.id ?? "elena",
  name: relayPerson?.name ?? world.me.name,
};
const acceptedRelay = {
  id: "relayed-acceptance",
  version: 2,
  sequence: 1,
  review: "accepted",
  words: "Accepted",
  who: takenBackBy.name,
  when: "Nov 25",
  channel: relayScene.verdictChannel,
  relayQuote: "The updated answers are ready for the support team.",
} as const satisfies EarlierVerdict;
const returnedRelay = {
  ...acceptedRelay,
  id: relayScene.standingVerdictId,
  sequence: 2,
  review: "changes_requested",
  words: "Returned",
  relayQuote: relayScene.verdictRelayQuote,
} as const satisfies EarlierVerdict;
const reviewRequest = requiredFixture(
  requests.find(
    ({ kind, target }) => kind === "Review" && target.section === "tasks",
  ),
  "a result review",
).id;
export const replacedTaskReview = {
  request: "R-57",
  nextRequest: reviewRequest,
};
const clearVerdict = `Makes ${relayScene.key}'s v2 unreviewed again`;
export function takenBackRelay(item: EarlierVerdict): EarlierVerdict {
  return {
    ...item,
    words: `${item.words} · taken back by ${takenBackBy.name} (Not me)`,
    voidedBy: takenBackBy,
  };
}
export const relayedVerdicts = {
  acceptance: acceptedRelay,
  returned: returnedRelay,
  preview: {
    acceptance: [clearVerdict],
    earlier: [
      `Leaves ${relayScene.key}'s v2 returned by ${takenBackBy.name} (review revision 2)`,
      `Keeps ${reviewRequest} resolved`,
    ],
    returned: [
      clearVerdict,
      `Reopens ${reviewRequest} waiting on ${takenBackBy.name}`,
    ],
    returnedWithAcceptance: [
      `Leaves ${relayScene.key}'s v2 accepted by ${takenBackBy.name} (review revision 1)`,
      `Keeps ${reviewRequest} resolved`,
    ],
  },
};

const variants: Partial<Record<string, Scene>> = {
  ...baseVariants,
  ...servedScenes,
};
variants["relayed-acceptance"] = {
  ...relayScene,
  status: "accepted",
  word: "Accepted",
  tone: "ok",
  why: acceptedRelay.words,
  standingVerdictId: acceptedRelay.id,
  verdictRelayQuote: acceptedRelay.relayQuote,
};
variants["relayed-verdict-pair"] = relayScene;
variants["relayed-verdict-reader"] = {
  ...relayScene,
  status: "to review",
  word: "To review",
  tone: "wait",
  why: "Waiting for review",
  viewer: otherReader.name,
  statusBy: undefined,
  standingVerdictId: undefined,
};
variants.subtasks = scenes.working;
variants["sub-task"] = {
  ...scenes.planned,
  facts: [
    ...scenes.planned.facts,
    {
      id: "parent",
      label: "Part of",
      value: "T-47",
      href: sampleTask("T-47"),
    },
  ],
};
variants.cancel = baseVariants["working-quiet"];
variants["delivered-details"] = scenes.delivered;
variants["delivered-tested"] = scenes.delivered;
variants["delivered-verdict"] = scenes.delivered;
variants["accepted-actions"] = baseVariants["accepted-others"];
variants["returned-actions"] = baseVariants["returned-other"];
variants["review-sheet"] = scenes.review;
variants["review-sheet-failed"] = scenes.review;
variants["failed-check-long"] = scenes.review;

const quietOther: Scene = {
  ...baseVariants["working-quiet"],
  viewer: "Elena Ortiz",
  role: "contributor",
};
const retriedTask: Scene = {
  ...scenes.working,
  id: "T-85",
  spaceId: "crew",
  key: "T-85",
  title: "Crew launch preview from the shared deck",
  space: "crew",
  spaceName: spaceName("crew"),
  viewer: "Miles Carter",
  why: "Started just now",
  facts: scenes.failed.facts.filter(({ id }) => id === "agent"),
  relatedTask: {
    title: scenes.failed.title,
    href: taskAddress(scenes.failed),
    relation: "Retry of T-29",
  },
};
const followedUpTask: Scene = {
  ...scenes.working,
  id: "T-86",
  spaceId: "crew",
  key: "T-86",
  title: "Partner checklist update",
  space: "crew",
  spaceName: spaceName("crew"),
  agent: "Quill",
  sponsor: "Priya Nair",
  why: "Started just now",
  facts: baseVariants.canceled.facts,
  relatedTask: {
    title: baseVariants.canceled.title,
    href: taskAddress(baseVariants.canceled),
    relation: "Follow-up to T-33",
  },
};
Object.assign(variants, {
  "working-sponsor": { ...scenes.working, viewer: "Miles Carter" },
  "quiet-other": quietOther,
  "cancel-lead": { ...quietOther, role: "admin" },
  "failed-other": { ...scenes.failed, viewer: "Elena Ortiz", ask: undefined },
  "viewer-result": { ...scenes.review, viewer: "Dana Brooks", role: "viewer" },
  "viewer-working": {
    ...scenes.working,
    viewer: "Dana Brooks",
    role: "viewer",
  },
  "suggestion-waiting": scenes.working,
  "suggestion-picked-up": scenes.working,
  "suggestion-addressed": scenes.working,
  "suggestion-declined": scenes.working,
  "not-started": {
    ...scenes.planned,
    why: "planned 1 d · not started",
    abandonable: true,
    role: "admin",
    facts: scenes.planned.facts.filter(({ id }) => id !== "starts"),
  },
  "upstream-canceled": {
    ...scenes.planned,
    why: "Blocked by T-38 · canceled",
    facts: scenes.planned.facts.filter(({ id }) => id !== "starts"),
  },
  "not-in-plan": { ...scenes.working, why: "left out of Quill’s plan" },
  "claim-lapsed": {
    ...scenes.working,
    why: "Updated 20 min ago",
    claimLapsed: true,
    claimLapsedSince: "10:40 AM",
    role: "admin",
  },
  "ended-without-result": {
    ...scenes.failed,
    why: "Ended without a result: nothing recorded for 24 h",
  },
  "no-reviewer": {
    ...scenes.delivered,
    tone: "ok",
    role: "owner",
    noReviewerReason: "No one else can review here yet",
  },
  "already-answered": {
    ...scenes.waiting,
    tone: "live",
    status: "working",
    word: "Working",
    why: "Send date confirmed",
    ask: undefined,
    answerAlready: "Already answered by you in chat at 10:24 AM",
  },
  "retry-started": retriedTask,
  "follow-up-started": followedUpTask,
});
export const linkedTaskStates = {
  [taskAddress(scenes.review)]: "review",
  [taskAddress(scenes.waiting)]: "waiting",
  [taskAddress(scenes.delivered)]: "delivered",
  [taskAddress(baseVariants["files-none"])]: "files-none",
  [taskAddress(retriedTask)]: "retry-started",
  [taskAddress(followedUpTask)]: "follow-up-started",
  [taskAddress(scenes.failed)]: "failed",
  [taskAddress(baseVariants.canceled)]: "canceled",
};

const interviewChapterData = [
  { number: 1, at: "09:20", headline: "Gathered 14 interview notes" },
  { number: 2, at: "09:49", headline: "Drafted all 14 follow-ups" },
  {
    number: 3,
    at: "10:12",
    headline: "Sent 9 of 14",
    state: "live" as const,
    counts: { files: 1 },
  },
];

const interviewEmails: NowContent = {
  headline: "Sent 9 of 14",
  brief: "Send a follow-up email after each customer interview.",
  elapsed: "1 h 12 min",
  emails: { sent: 9, total: 14 },
  chapters: interviewChapterData.map(({ at, ...chapter }) => ({
    ...chapter,
    when: formats("en").clockTime(at),
  })),
  drafts: [
    {
      id: "d-1",
      label: "Interview follow-ups",
      href:
        routePath("files", { namespace: world.org.slug, space: "research" }) +
        "?task=T-47",
    },
  ],
};

const refundSteps: NowContent = {
  headline: "Matched 18 of 24 orders",
  brief: "Review the orders in batch 3 before sending refunds.",
  elapsed: "38 min",
  steps: { current: 4, total: 7 },
  looking: ["Dana Brooks"],
  chapters: [
    { number: 1, when: "9:42 AM", headline: "Opened the store export" },
    {
      number: 2,
      when: "9:56 AM",
      headline: "Separated orders that need a second look",
    },
    {
      number: 3,
      when: "10:16 AM",
      headline: "Matched 18 of 24 orders",
      state: "live",
    },
  ],
  drafts: [
    {
      id: "d-2",
      label: "Matched orders",
      href:
        routePath("files", { namespace: world.org.slug, space: "ops" }) +
        "?task=T-41",
    },
    {
      id: "d-2-link",
      label: "Refund rules doc",
      kind: "link",
      host: "docs.rowanfield.example",
      url: "https://docs.rowanfield.example/ops/refund-rules",
      ...(world.people[0]
        ? {
            cantOpenNotice: `${world.people[0].name} can’t open this · Nov 18`,
          }
        : {}),
    },
  ],
};

const supportMacros: NowContent = {
  headline: supportMacrosHeadline,
  brief: "Draft support replies for the questions that come up most often.",
  quietPrompt: `Continue T-46 or end it with a reason: ${taskShortLink("T-46")}`,
  chapters: [
    { number: 1, when: "3:30 AM", headline: "Read the support notes" },
    {
      number: 2,
      when: "4:10 AM",
      headline: supportMacrosHeadline,
      state: "live",
    },
  ],
  drafts: [
    {
      id: "d-3",
      label: "Support replies",
      href:
        routePath("files", { namespace: world.org.slug, space: "ops" }) +
        "?task=T-46",
    },
  ],
};

const launchSchedule: NowContent = {
  headline: "Drafting the Fleet email",
  brief: "Schedule the launch emails for Starter, Crew and Fleet.",
  chapters: [
    { number: 1, when: "Nov 24", headline: "Read the launch calendar" },
    {
      number: 2,
      when: "Nov 25",
      headline: "Drafting the Fleet email",
      state: "live",
    },
  ],
};

const storyReviewCalls: NowContent = {
  headline: "Which customers go first?",
  waitingFor: "Miles Carter",
  brief: "Book a call with each customer whose story we want to tell.",
  chapters: [
    { number: 1, when: "Nov 25", headline: "Listed the customers to call" },
    {
      number: 2,
      when: "Nov 25",
      headline: "Asked which customers go first",
      state: "live",
    },
  ],
};

const failedPreview: FailedContent = {
  brief:
    "Make a preview of the Crew launch that people can open without Keynote.",
  failure: "Can’t open crew-launch-preview.key",
  tried: "Opened the link twice, and looked in the launch folder",
  needs: "The launch deck, shared so Harbor can open it",
  next: "Make the preview from the deck, then check it against the plan sheet",
};

function sampleTask(key: string, space = "ops") {
  return routePath("task", { namespace: "rowanfield", space, key });
}

function sampleEntry(path: string) {
  return routePath("knowledge", {
    namespace: "rowanfield",
    space: "ops",
    path,
  });
}

const plannedSuppliers: PlannedContent = {
  brief: "One list of every supplier we pay, with who approves each.",
  status: "Starts Monday",
  blockedBy: [
    {
      label: "Close the September books",
      href: sampleTask("T-31"),
      agent: "Ledger",
      state: "Working",
    },
    {
      label: "Confirm who signs for Operations",
      href: sampleTask("T-34"),
      agent: "Quill",
      state: "Planned",
    },
  ],
  blocks: [
    {
      label: "Review supplier contracts before renewal",
      href: sampleTask("T-52"),
      agent: "Scout",
      state: "Planned",
    },
  ],
  knowledge: [
    { label: "vendor-list", href: sampleEntry("vendor-list") },
    {
      label: "spending-approvals",
      href: sampleEntry("spending-approvals"),
      removed: true,
    },
  ],
};

const canceledOnePager: CanceledContent = {
  actor: "Priya Nair",
  why: "The launch kit already has a partner brief.",
  replacement: {
    label: "Partner launch kit",
    href: routePath("task", {
      namespace: "rowanfield",
      space: "crew",
      key: "T-36",
    }),
    agent: "Quill",
    state: "Working",
  },
  partial: "Quill drafted the introduction and the partner checklist.",
  sideEffect: "The draft was saved in Crew marketing. Nothing was sent.",
  followUpPrompt: `Start a new task linked to T-33: ${taskShortLink("T-33")}. Use the saved partner checklist.`,
};

const canceledMacros: CanceledContent = {
  actor: "Miles Carter",
  why: "",
  partial: "Tide drafted the first support replies.",
  followUpPrompt: `Start a new task linked to T-46: ${taskShortLink("T-46")}. Continue from the draft support replies.`,
};

const deliveredSummary: DeliveredContent = {
  brief: "Sum up the launch week for Elena, every Friday.",
  document: launchWeek,
};

const summaryFile = fromDoc(launchWeek, {
  kind: "document",
  group: "support",
  version: 1,
  summary: "Weekly record of progress, blockers and next steps",
});

const summaryTested: TaskPageViewProps["tested"] = [
  {
    id: "V-1",
    title: "The summary covers the current launch blockers",
    state: "claimed",
    who: "Lark",
    words: "The plan sheet conflict and the returned FAQ are both included.",
    evidence: launchWeek.name,
  },
];

const crewResults = [
  { title: scenes.review.title, key: "T-19", state: "To review" },
  { title: scenes.waiting.title, key: "T-22", state: "Waiting on Elena" },
  { title: scenes.failed.title, key: "T-29", state: "Failed" },
  { title: scenes.delivered.title, key: "T-51", state: "Done" },
  { id: "T-44", title: "Merge discount rules", key: "T-44", state: "Done" },
];

function taskRecordFor(scene: Scene): TaskPageViewProps["taskRecord"] {
  const common = scene.facts.some(
    ({ href }) =>
      href ===
      routePath("goal", { namespace: "rowanfield", space: "crew", key: "G-1" }),
  )
    ? crewResults
        .filter(({ key }) => key !== scene.key)
        .map(({ key, title, state }) => ({
          title,
          state,
          href: routePath("task", {
            namespace: "rowanfield",
            space: "crew",
            key: key,
          }),
        }))
    : undefined;
  switch (scene.key) {
    case "T-19":
      return {
        started: "Nov 20",
        ended: scene.word === "Returned" ? undefined : "Nov 24",
        related: common,
        peopleSteppedIn: [{ who: firstReturn.who, words: firstReturn.words }],
      };
    case "T-51":
      return {
        started: "Nov 21",
        ended: "Nov 23",
        related: common,
        peopleSteppedIn: [],
      };
    case "T-29":
      return {
        started: "Nov 23",
        ended: "Nov 24",
        related: common,
        peopleSteppedIn: [],
      };
    case "T-44":
      return {
        ended: "Today, 3 h ago",
        related: common,
        peopleSteppedIn: [],
      };
    default:
      return { related: common, peopleSteppedIn: [] };
  }
}

const suggestion = {
  id: "S-1",
  words: "Give dispatchers one clear next step in each email.",
  sent: "Nov 25, 7:12 AM",
};
const pickedUpSuggestion = { ...suggestion, pickedUp: "Nov 25, 9:49 AM" };

export function taskSample(
  state: string,
  phone: boolean,
  reconnected: boolean,
  versionSeen: boolean,
  started: readonly string[],
) {
  const sample = baseTaskSample(
    state,
    phone,
    reconnected,
    versionSeen,
    started,
  );
  return withTools(servedSample(state, sample));
}

const lifecycleSamples: Partial<Record<string, TaskPageViewProps["content"]>> =
  {
    subtasks: {
      now: interviewEmails,
      subtasks: {
        items: [
          {
            label: "Draft replies for the dispatcher interviews",
            href: sampleTask("T-72", "research"),
            state: "Planned",
          },
          {
            label: "Check every quote against the interview notes",
            href: sampleTask("T-73", "research"),
            agent: "Quill",
            state: "Working",
          },
          {
            label: "Collect the open questions for Miles",
            href: sampleTask("T-74", "research"),
            agent: "Scout",
            state: "Done",
          },
        ],
        more: "and 2 more",
      },
    },
    "sub-task": { planned: plannedSuppliers },
    "working-sponsor": { now: interviewEmails },
    "quiet-other": { now: supportMacros, canceled: canceledMacros },
    "cancel-lead": { now: supportMacros, canceled: canceledMacros },
    "viewer-working": { now: interviewEmails },
    "failed-other": {
      failed: {
        ...failedPreview,
        retrySummary: "Harbor needs the launch deck",
      },
      history: failedHistory,
    },
    "suggestion-waiting": {
      now: {
        ...interviewEmails,
        suggestions: [
          {
            ...suggestion,
            wait: "not picked up · 3 h · Harbor’s last call 4 h ago",
          },
        ],
      },
    },
    "suggestion-picked-up": {
      now: { ...interviewEmails, suggestions: [pickedUpSuggestion] },
    },
    "suggestion-addressed": {
      now: {
        ...interviewEmails,
        suggestions: [
          {
            ...pickedUpSuggestion,
            addressed: {
              chapter: 3,
              when: "Nov 25, 10:12 AM",
              label: "Sent 9 of 14",
              href:
                routePath("task_live", {
                  namespace: "rowanfield",
                  space: "research",
                  key: "T-47",
                }) + "?at=3",
            },
          },
        ],
      },
      history: interviewChapterData.map(({ at, headline }, index) => ({
        number: index + 1,
        when: `Nov 25, ${formats("en").clockTime(at)}`,
        headline,
        dateTime: `2026-11-25T${at}:00+01:00`,
        path:
          routePath("task_live", {
            namespace: "rowanfield",
            space: "research",
            key: "T-47",
          }) + `?at=${String(index + 1)}`,
        author: "Harbor",
        records:
          index === 2
            ? [
                {
                  id: "follow-up-next-step",
                  title: "Interview follow-up emails",
                  words: "Each of the nine follow-ups gives a clear next step.",
                  author: "Harbor",
                },
              ]
            : [],
      })),
    },
    "suggestion-declined": {
      now: {
        ...interviewEmails,
        suggestions: [
          {
            ...pickedUpSuggestion,
            declined: {
              when: "Nov 25, 10:12 AM",
              words:
                "These emails confirm what we heard. Dispatchers get the next step once we agree on it.",
            },
          },
        ],
      },
    },
    "not-started": {
      planned: { ...plannedSuppliers, status: "Not started" },
      canceled: {
        actor: "Elena Ortiz",
        why: "",
        partial: "None stated",
        followUpPrompt:
          "Start a new task linked to T-45: " + taskShortLink("T-45"),
      },
    },
    "upstream-canceled": {
      planned: {
        ...plannedSuppliers,
        status: "Planned",
        blockedBy: [
          {
            label: "Tidewater invoice",
            href: sampleTask("T-38"),
            agent: "Scout",
            state: "Canceled",
          },
        ],
      },
    },
    "not-in-plan": { now: interviewEmails },
    "not-in-force": {
      now: {
        headline: "Drafted the setup checklist",
        brief: "Write one guide partners can use to get started with Crew.",
        elapsed: "34 min",
        chapters: [
          {
            number: 1,
            when: "10:06 AM",
            headline: "Read the Crew setup notes",
          },
          {
            number: 2,
            when: "10:24 AM",
            headline: "Drafted the setup checklist",
            state: "live",
          },
        ],
      },
    },
    "claim-lapsed": {
      now: interviewEmails,
      canceled: {
        actor: "Elena Ortiz",
        why: "",
        partial: "Harbor sent 9 of 14 follow-ups.",
        followUpPrompt:
          "Start a new task linked to T-47: " + taskShortLink("T-47"),
      },
    },
    "ended-without-result": {
      failed: {
        ...failedPreview,
        expired: true,
        tried: "Opened the shared task. No preview was recorded.",
        next: "Make the launch preview",
        needs: "The shared launch deck",
      },
    },
    "already-answered": { now: launchSchedule },
    "retry-started": {
      now: {
        headline: "Opening the shared launch deck",
        brief: failedPreview.brief,
      },
    },
    "follow-up-started": {
      now: {
        headline: "Reviewing the saved partner checklist",
        brief: "Update the checklist with the launch kit’s new contact.",
      },
    },
  };

const octoberOrder: NowContent = {
  headline: "Holding the print order.",
  brief: "Pay Tidewater Print for the October print order.",
};

const supportingSamples: Partial<Record<string, TaskPageViewProps["content"]>> =
  {
    working: { now: interviewEmails },
    "panel-working": { now: interviewEmails },
    suggest: { now: interviewEmails },
    "working-steps": { now: refundSteps },
    "working-quiet": { now: supportMacros, canceled: canceledMacros },
    cancel: { now: supportMacros, canceled: canceledMacros },
    waiting: { now: launchSchedule },
    "waiting-answer": { now: launchSchedule },
    gate: { now: octoberOrder },
    "gate-step-up": { now: octoberOrder },
    approval: {
      now: {
        ...octoberOrder,
        brief: "Print the November handouts.",
        headline: "Holding the November handouts.",
      },
    },
    other: { now: storyReviewCalls },
    planned: { planned: plannedSuppliers },
    failed: { failed: failedPreview, history: failedHistory },
    canceled: { canceled: canceledOnePager, history: canceledHistory },
    delivered: { delivered: deliveredSummary, history: deliveredHistory },
    result: { history: resultHistory },
  };

const knownScenes: Partial<Record<string, Scene>> = scenes;
// Built lazily so the sample cycle between task and space-goals doesn't read notInForceGoal during init.
const notInForceScene = (): Scene => ({
  id: "T-97",
  spaceId: "crew",
  kind: "now",
  status: "working",
  key: "T-97",
  title: "Draft the Crew partner guide",
  space: "crew",
  spaceName: spaceName("crew"),
  viewer: world.me.name,
  agent: "Harbor",
  sponsor: "Miles Carter",
  tone: "live",
  word: "Working",
  why: `${notInForceGoal.key} is not started: agents wait until Sam approves it`,
  facts: [
    {
      id: "goal",
      label: "Goal",
      value: notInForceGoal.title,
      href: goalAddress("crew", notInForceGoal.key),
    },
    { id: "agent", label: "Agent", value: "Harbor", who: "Harbor" },
  ],
  comments: 0,
});
const sceneFor = (state: string): Scene =>
  state === "not-in-force"
    ? notInForceScene()
    : (variants[state] ?? knownScenes[state] ?? scenes.review);

function baseTaskSample(
  state: string,
  phone: boolean,

  reconnected: boolean,
  versionSeen: boolean,
  started: readonly string[],
) {
  const long = state === "worst";
  const empty = state === "empty";
  const content: TaskPageViewProps["content"] =
    lifecycleSamples[state] ??
    servedContent[state] ??
    supportingSamples[state] ??
    supportingSamples[sceneFor(state).kind] ??
    {};
  const filesKey = state.replace(/^files-/, "");
  const fileState =
    filesKey !== state && Object.hasOwn(fileStates, filesKey)
      ? (filesKey as FileState)
      : undefined;
  const earlier = state === "earlier-version";
  const firstVersion =
    state === "review-v1" ||
    earlier ||
    fileState === "first" ||
    (state === "stale" && !versionSeen);
  const returned = state.startsWith("returned") || fileState === "returned";
  const noFiles = empty || fileState === "none";
  let scene = long ? worstCase(sceneFor(state)) : sceneFor(state);
  const records = recordsFor(
    fileState ??
      (noFiles
        ? "none"
        : firstVersion
          ? "first"
          : long
            ? "many"
            : returned
              ? "returned"
              : "review"),
    long,
    { spaceId: scene.spaceId, taskId: scene.id },
  ).map((file) =>
    state === "hidden-text" && file.id === "launch"
      ? {
          ...file,
          hiddenRun: {
            label: "1 HTML comment",
            words: "Check launch timing with Support before sending.",
          },
        }
      : file,
  );
  if (
    scene.kind === "failed" &&
    scene.ask &&
    scene.ask.prompt &&
    content.failed
  ) {
    const { next, needs } = content.failed;
    const subject = `${scene.key}: ${taskShortLink(scene.key)}`;
    scene = {
      ...scene,
      ask: {
        ...scene.ask,
        prompt: {
          ...scene.ask.prompt,
          text: `Start a new task linked to ${subject}. Last next step: ${next ?? ""}. It needs: ${needs ?? ""}.`,
        },
      },
    };
  }
  const newTask =
    state === "failed" && started.includes("retry-started")
      ? retriedTask
      : state === "canceled" && started.includes("follow-up-started")
        ? followedUpTask
        : undefined;
  if (newTask) {
    scene = {
      ...scene,
      relatedTask: {
        title: newTask.title,
        href: taskAddress(newTask),
        relation:
          state === "failed" ? "Retried as T-85" : "Followed up as T-86",
      },
    };
  }
  const delivered = scene.kind === "delivered";
  const resultChoices =
    earlier ||
    (!firstVersion && !noFiles && !delivered && scene.kind === "result")
      ? [
          {
            key: "saved:2",
            label: "Version 2",
            version: 2,
            attempt: 2,
            kind: "saved" as const,
            review: state.startsWith("relayed-") ? scene.word : "to review",
            date: "Nov 24",
          },
          {
            key: "saved:1",
            label: "Version 1",
            version: 1,
            attempt: 1,
            kind: "saved" as const,
            review: "returned",
            date: "Nov 20",
          },
        ]
      : undefined;
  const availability =
    (
      ["loading", "no-access", "not-found", "read-only", "offline"] as const
    ).find((edge) => edge === state && !reconnected) ?? "ready";
  return {
    layout:
      state === "panel" || state === "panel-working" || fileState === "panel"
        ? "panel"
        : "page",
    scene,
    device: phone ? "phone" : "desktop",
    version: firstVersion || delivered || fileState === "none" ? 1 : 2,
    latestVersion: earlier ? 2 : undefined,
    resultChoices,
    availability,
    long,
    taskRecord: taskRecordFor(scene),
    canAccept: state !== "may-not-accept" && scene.role !== "viewer",
    canAct: availability === "ready" && scene.role !== "viewer",
    isSponsor: scene.viewer === scene.sponsor,
    canCancelTask:
      availability === "ready" &&
      scene.role !== "viewer" &&
      (scene.viewer === scene.sponsor ||
        scene.role === "owner" ||
        scene.role === "admin") &&
      Boolean(
        scene.abandonable || content.now?.quietPrompt || scene.claimLapsed,
      ),
    canAnswer:
      scene.ask?.answerer === undefined || scene.ask.answerer === scene.viewer,
    waitingOnReviewer:
      state === "may-not-accept" ? "Waiting on Elena Ortiz" : undefined,
    actors: taskActors,
    taskHref: taskAddress(scene),
    shortLink: taskShortLink(scene.key),
    stale: state === "stale" && !versionSeen,
    stepUp: state === "gate-step-up",
    historyLocations:
      scene.kind === "result" && !noFiles
        ? {
            title: 1,
            a4: 2,
            a9: 2,
            "V-1": firstVersion ? 1 : 3,
            "V-2": firstVersion ? 1 : 2,
            "V-3": 1,
            "decision-0": 2,
            "decision-1": 2,
            "decision-2": 3,
            verdict: 1,
            question: 3,
          }
        : undefined,
    acceptanceAuthority: "An owner or admin of Crew launch may accept it.",
    mode:
      state === "cancel-lead" || state === "cancel"
        ? "cancel"
        : state === "ask-for-review"
          ? "reviewers"
          : "ask",
    tab:
      state === "file-open" || (!delivered && fileState)
        ? "files"
        : empty || state === "delivered-details" || state === "details-record"
          ? "details"
          : "result",
    initialDetails:
      state === "file-open" ||
      (!delivered && Boolean(fileState)) ||
      state === "delivered-details" ||
      state === "details-record",
    initialTested:
      state === "check" ||
      state === "file-tested" ||
      state === "delivered-tested",
    initialCheck: state === "check" ? "V-2" : undefined,
    verdict:
      state === "accepted" || fileState === "accepted" ? "accepted" : undefined,
    verdictReason: returned ? secondReturn.words : undefined,
    dialog:
      state === "changes" ||
      state === "changes-agent-gone" ||
      state === "accepted-actions"
        ? "changes"
        : state === "decline"
          ? "declined"
          : [
                "delivered-verdict",
                "returned-actions",
                "hidden-text",
                "stale",
                "may-not-accept",
                "review-sheet",
                "review-sheet-failed",
              ].includes(state)
            ? "accepted"
            : undefined,
    decisionOpen: state === "waiting-answer",
    chapter:
      state === "history" || state === "when"
        ? state === "when"
          ? 2
          : 0
        : undefined,
    initialTestedRow:
      state === "file-tested" ? "V-1" : state === "check" ? "V-2" : undefined,
    nextAsk:
      scene.kind === "result" && scene.viewer === "Elena Ortiz"
        ? nextAsk
        : undefined,
    reviewers:
      state === "no-reviewer"
        ? []
        : ["Priya Nair", "Miles Carter", "Alex Novak"],
    tested: delivered
      ? summaryTested
      : noFiles
        ? []
        : long
          ? manyTested
          : tested,
    earlierTested: delivered
      ? summaryTested
      : noFiles
        ? []
        : tested.map(({ id, title }) => ({
            id,
            title,
            state: "unchecked" as const,
          })),
    documents: noFiles
      ? []
      : fileState === "mixed"
        ? [
            ...requested,
            ...records
              .filter(({ kind }) => kind === "deck" || kind === "pdf")
              .map((record) => readDocument(record)),
          ]
        : fileState === "first"
          ? requested.slice(0, 1)
          : requested,
    files: (delivered
      ? [summaryFile, ...records.filter(({ addedBy }) => addedBy !== undefined)]
      : ["failed", "canceled", "planned"].includes(scene.kind)
        ? []
        : records
    ).map(withPreview),
    planSheet: delivered ? "" : planSheet,
    fileComments: comments,
    confidence: delivered
      ? {
          level: "Medium confidence",
          words: "The preview and pricing page still need confirmation.",
        }
      : noFiles
        ? { level: "", words: "" }
        : firstVersion
          ? {
              level: "Low confidence",
              words: "The user limit is still unconfirmed.",
            }
          : confidence,
    earlierVerdicts:
      empty || delivered || fileState === "none"
        ? []
        : state === "relayed-verdict-reader"
          ? [returnedRelay, acceptedRelay].map(takenBackRelay)
          : state === "relayed-verdict-pair"
            ? [acceptedRelay]
            : state === "relayed-verdict"
              ? [
                  {
                    ...firstReturn,
                    id: "verdict-relayed-voided",
                    sequence: 2,
                    who: secondReturn.who,
                    at: "2026-11-20T13:02:00+01:00",
                    when: "Nov 20",
                    review: "changes_requested" as const,
                    words: `returned v${String(firstReturn.version)} by ${secondReturn.who} · taken back by ${secondReturn.who} (Not me)`,
                    channel: relayScene.verdictChannel,
                    relayBy: secondReturn.who,
                    relayQuote: "Hold off until answer 9 links the sheet.",
                    voidedBy: {
                      id: "019ba8d1-c480-7c12-82c9-001970990001",
                      name: secondReturn.who,
                    },
                  },
                  firstReturn,
                ]
              : returned
                ? [secondReturn, firstReturn]
                : [firstReturn],
    reading:
      noFiles || delivered
        ? undefined
        : returned
          ? {
              fileId: "faq",
              places: [
                {
                  fileId: "faq",
                  blockId: "a9",
                  notes: [
                    {
                      author: secondReturn.who,
                      label: "Elena Ortiz asked for changes",
                      words: secondReturn.words,
                      date: "Version 2, today",
                    },
                    {
                      author: "Harbor",
                      label: "Harbor asks you:",
                      reviewLine: review.title,
                      words: review.title,
                    },
                  ],
                },
              ],
            }
          : {
              fileId: "faq",
              places: [
                {
                  fileId: "faq",
                  blockId: "a4",
                  notes: [
                    {
                      author: "Harbor",
                      label: "Harbor asks",
                      reviewLine: firstVersion
                        ? "Check the user limit in answer 4 before support uses it."
                        : review.title,
                      words:
                        "Is 25 the right user limit? I took it from the plan sheet.",
                      age: "1 day ago",
                    },
                    {
                      author: firstReturn.who,
                      words: firstReturn.words,
                      date: "Version 1, Nov 20",
                      sinceVersion: 2,
                    },
                  ],
                },
                ...(!firstVersion
                  ? [
                      {
                        fileId: "faq",
                        blockId: "a9",
                        notes: [
                          {
                            author: "Harbor",
                            label: "Harbor asks",
                            words: confidence.words,
                            date: confidence.level,
                            age: "1 day ago",
                          },
                        ],
                      },
                    ]
                  : []),
              ],
            },
    details: delivered
      ? {
          next: "Pick the send date for the Starter email.",
          decisions: [],
          deadEnds: [],
          notes: ["The prices and limits still disagree."],
        }
      : empty || fileState === "none"
        ? { next: "", decisions: [], deadEnds: [], notes: [] }
        : {
            next: nextStep,
            decisions,
            deadEnds: [deadEnd],
            notes: [otherNote],
          },
    content: fileState === "none" ? {} : content,
  } satisfies Partial<TaskPageViewProps> & {
    earlierTested: TaskPageViewProps["tested"];
  };
}
