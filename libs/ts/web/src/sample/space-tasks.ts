import type { DecisionDetails } from "../views/spaces/requests/request";
import { routePath } from "../routes";
import { requiredFixture } from "./required-fixture";
import { agent, world } from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import type { Ask, Scene, Tested } from "../views/spaces/tasks/task-page/model";
import { validTaskVerdictReason } from "../views/spaces/tasks/task-page/task-verdict-reason";
import type {
  EarlierVerdict,
  Verdict,
} from "../views/spaces/tasks/task-page/use-task";
import {
  longAge,
  statusWord,
} from "../views/spaces/tasks/tasks-list/task-appearance";
import { orgPath } from "./spaces";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import { storyRequestRecordKey } from "./story-records";
import { taskAddress } from "./task-address";
import { launchWeek } from "./task-documents";
import {
  firstReturn,
  headline,
  question,
  review,
  scenes,
  secondReturn,
  supportHandoverReturn,
} from "./task-rows";
import { requests as inboxRequests } from "./inbox";

const viewer = world.me.name;
const sendDate = scenes.waiting.ask;
const faqHeadline = headline;
const faqQuestion = question;
const ruleQuestion = requiredFixture(
  inboxRequests.find((request) => request.id === "R-31"),
  "Crew Rule support question",
);
const ruleQuestionAgent = requiredFixture(
  agent(ruleQuestion.asker),
  ruleQuestion.asker,
);
export const crewRuleSupportTask: Task = {
  id: requiredFixture(ruleQuestion.target.objectKey, "Crew Rule support task"),
  spaceId: "crew",
  recordId: ruleQuestion.target.objectId,
  agentId: ruleQuestion.askerId,
  waiterId: ruleQuestion.assignedToId,
  key: requiredFixture(ruleQuestion.target.objectKey, "Crew Rule support task"),
  title: ruleQuestion.target.title,
  href: ruleQuestion.target.href,
  agent: ruleQuestion.asker,
  sponsor: ruleQuestionAgent.sponsor,
  goal: "G-1",
  group: "waiting",
  status: "waiting",
  reason: ruleQuestion.question,
  waiter: viewer,
  requests: [
    {
      taskId: requiredFixture(
        ruleQuestion.target.objectKey,
        "Crew Rule support task",
      ),
      spaceId: ruleQuestion.target.spaceId,
      id: ruleQuestion.id,
      recordId: ruleQuestion.recordId,
      answererId: ruleQuestion.assignedToId,
      kind: "answer",
      who: ruleQuestion.asker,
      verb: "asks",
      title: ruleQuestion.question,
      short: ruleQuestion.question,
      act: "Answer",
      version: 1,
      answerer: viewer,
      age: ruleQuestion.age,
      options: ruleQuestion.options,
    },
  ],
  age: ruleQuestion.age,
  minutes: ruleQuestion.minutes,
};
const webinarAsk: Ask = {
  taskId: "T-61",
  spaceId: "crew",
  id: "T-61-question",
  recordId: "request-demo-webinar-speakers",
  answererId: "miles",
  kind: "answer",
  who: "Harbor",
  verb: "asks",
  title: "Who should speak at the Crew launch webinar?",
  short: "Who should speak?",
  act: "Answer",
  answerer: "Miles Carter",
  age: "3 h",
  options: [
    { id: "support", label: "Ask Priya and Dana to speak", recommended: true },
    { id: "lead", label: "Ask Elena to speak" },
  ],
  meanwhile: "Drafting the webinar invite.",
  fallback: "I’ll keep the speaker list open until Miles answers.",
};

const crewTasks: Task[] = [
  {
    id: "T-22",
    recordId: "task-demo-launch-schedule",
    waiterId: "elena",
    spaceId: "crew",
    key: "T-22",
    title: scenes.waiting.title,
    reason: "Harbor needs a send date",
    agent: "Harbor",
    agentId: "harbor",
    sponsor: "Miles Carter",
    group: "waiting",
    status: "waiting",
    goal: "G-1",
    waiter: viewer,
    ask: sendDate.title,
    requests: [sendDate],
    age: "14 h",
    minutes: 840,
  },
  {
    id: "T-61",
    recordId: "task-demo-webinar-invite",
    spaceId: "crew",
    key: "T-61",
    title: "Crew webinar invite",
    reason: "Miles needs to choose the speakers",
    agent: "Harbor",
    agentId: "harbor",
    sponsor: "Miles Carter",
    group: "waiting",
    status: "waiting",
    goal: "G-5",
    waiter: "Miles Carter",
    waiterId: "miles",
    ask: webinarAsk.title,
    requests: [webinarAsk],
    age: "3 h",
    minutes: 180,
  },
  {
    id: "T-19",
    recordId: "task-demo-crew-faq",
    spaceId: "crew",
    key: "T-19",
    title: scenes.review.title,
    reason: faqHeadline,
    agent: "Harbor",
    agentId: "harbor",
    sponsor: "Miles Carter",
    group: "review",
    status: "to review",
    goal: "G-1",
    waiter: viewer,
    ask: faqQuestion,
    age: "1 d",
    minutes: 1440,
    result: "crew-faq.md",
  },
  {
    id: "T-62",
    spaceId: "crew",
    key: "T-62",
    title: "Starter upgrade guide",
    reason: "The Crew user limit is in the guide.",
    agent: "Quill",
    agentId: "quill",
    sponsor: "Priya Nair",
    group: "review",
    status: "to review",
    goal: "G-1",
    waiter: "Priya Nair",
    age: "5 d",
    minutes: 7200,
    result: "starter-upgrade.pptx",
  },
  {
    id: "T-63",
    spaceId: "crew",
    key: "T-63",
    title: "Webinar run sheet",
    reason: "The revised running order leaves time for questions.",
    agent: "Harbor",
    agentId: "harbor",
    sponsor: "Miles Carter",
    group: "review",
    status: "to review",
    goal: "G-5",
    waiter: "Miles Carter",
    age: "6 h",
    minutes: 360,
    result: "webinar-run-sheet.xlsx",
  },
  {
    id: "T-64",
    spaceId: "crew",
    key: "T-64",
    title: "Help center introduction",
    reason: "The plan names match the plan sheet.",
    agent: "Lark",
    agentId: "lark",
    sponsor: viewer,
    group: "review",
    status: "to review",
    goal: "G-1",
    waiter: "Priya Nair",
    age: "3 h",
    minutes: 180,
    result: "help-center-intro.md",
  },
  {
    id: "T-29",
    recordId: "task-demo-crew-launch-preview",
    spaceId: "crew",
    key: "T-29",
    title: scenes.failed.title,
    reason: "Can’t open crew-launch-preview.key",
    agent: "Harbor",
    agentId: "harbor",
    sponsor: "Miles Carter",
    group: "failed",
    status: "failed",
    goal: "G-1",
    age: "1 d",
    minutes: 1440,
    incomplete: true,
  },
  {
    id: "T-65",
    recordId: "task-demo-crew-launch-macros",
    spaceId: "crew",
    key: "T-65",
    title: "Crew launch macros",
    reason: "Quiet for 6 h",
    agent: "Lark",
    agentId: "lark",
    sponsor: viewer,
    group: "failed",
    status: "quiet",
    goal: "G-1",
    age: "6 h",
    minutes: 360,
  },
  {
    id: "T-66",
    spaceId: "crew",
    key: "T-66",
    title: "Webinar follow-up draft",
    reason: "Priya returned v1",
    agent: "Lark",
    agentId: "lark",
    sponsor: viewer,
    group: "returned",
    status: "returned",
    goal: "G-5",
    age: "4 h",
    minutes: 240,
    result: "webinar-follow-up.md",
    reviewActor: "Priya Nair",
    reviewReason: "Link to the Crew plan sheet before sharing.",
  },
  {
    id: "T-67",
    recordId: "task-demo-crew-launch-assets",
    spaceId: "crew",
    key: "T-67",
    title: "Check launch assets",
    reason: "Checked 4 of 8 launch assets",
    agent: "Lark",
    agentId: "lark",
    sponsor: viewer,
    group: "working",
    status: "working",
    goal: "G-1",
    age: "4 min",
    minutes: 4,
    steps: "4 of 7",
  },
  {
    id: "T-43",
    recordId: "task-demo-crew-help-center",
    spaceId: "crew",
    key: "T-43",
    title: "Help center page",
    reason: "Writing how to change plans",
    agent: "Harbor",
    agentId: "harbor",
    sponsor: "Miles Carter",
    group: "working",
    status: "working",
    goal: "G-1",
    age: "4 min",
    minutes: 4,
    steps: "4 of 7",
  },
  {
    id: "T-68",
    spaceId: "crew",
    key: "T-68",
    title: "Help center publication order",
    reason: "Blocked by T-70",
    blocker: "Blocked by T-70",
    agent: "Quill",
    agentId: "quill",
    sponsor: "Priya Nair",
    group: "planned",
    status: "planned",
    origin: "planned",
    goal: "G-1",
  },
  {
    id: "T-51",
    spaceId: "crew",
    key: "T-51",
    title: scenes.delivered.title,
    reason: "Delivered to Elena",
    agent: "Lark",
    agentId: "lark",
    sponsor: viewer,
    group: "done",
    status: "delivered",
    goal: "G-1",
    age: "2 d",
    minutes: 2880,
  },
  {
    id: "T-44",
    spaceId: "crew",
    key: "T-44",
    title: "Merge discount rules",
    reason: "Merged into one rule",
    agent: "Quill",
    agentId: "quill",
    sponsor: "Priya Nair",
    group: "done",
    status: "done",
    goal: "G-1",
    age: "3 h",
    minutes: 180,
  },
  {
    id: "T-33",
    spaceId: "crew",
    key: "T-33",
    title: "Partner one-pager",
    reason: "Canceled by Priya Nair",
    agent: "Quill",
    agentId: "quill",
    sponsor: "Priya Nair",
    group: "canceled",
    status: "canceled",
    goal: "G-1",
  },
];

const foldReviewTask: Task = {
  id: "T-69",
  spaceId: "crew",
  key: "T-69",
  title: "Crew email checklist",
  reason: "The launch emails use the names on the Crew plan sheet.",
  agent: "Harbor",
  agentId: "harbor",
  sponsor: "Miles Carter",
  group: "review",
  status: "to review",
  goal: "G-1",
  waiter: viewer,
  age: "1 d",
  minutes: 1440,
  result: "crew-email-checklist.md",
};

const refunds = requiredFixture(
  world.tasks.find((task) => task.space === "ops" && task.key === "T-41"),
  "T-41",
);
const refundQuestion = requiredFixture(
  world.requests.find(({ id }) => id === "r2"),
  "Refund order question",
);

const otherSpaceTasks = [
  {
    id: refunds.key,
    recordId: refunds.id,
    spaceId: refunds.space,
    space: refunds.space,
    key: refunds.key,
    title: refunds.title,
    reason: refunds.now,
    agent: refunds.agent,
    sponsor: "Miles Carter",
    group: "working",
    status: "working",
    age: refunds.age,
    minutes: 4,
    steps: "4 of 7",
    requests: [
      {
        taskId: refunds.key,
        spaceId: refunds.space,
        id: refundQuestion.id,
        recordId: "request-demo-refund-order",
        kind: "answer",
        who: refundQuestion.agent,
        verb: "asks",
        title: refundQuestion.q,
        short: refundQuestion.q,
        act: "Answer",
        version: 1,
        age: refundQuestion.age,
        answerer: viewer,
        options: refundQuestion.options
          .filter((label) => label !== "Write my own answer")
          .map((label, index) => ({ id: String(index + 1), label })),
        meanwhile: refundQuestion.meanwhile,
        fallback: refundQuestion.fallback,
      },
    ],
  },
] satisfies (Task & { space: string })[];

const searchTaskFixtures = [
  {
    id: world.searchExamples.nonLatinTask.key,
    recordId: "task-demo-interview-plan",
    spaceId: world.searchExamples.nonLatinTask.space,
    ...world.searchExamples.nonLatinTask,
    reason:
      "Drafting interview questions for the next customer research round.",
    agent: "Tide",
    agentId: "tide",
    sponsor: "Miles Carter",
    group: "working",
    status: "working",
  },
  {
    id: world.searchExamples.forecastTask.key,
    recordId: "task-demo-quarterly-forecast",
    spaceId: world.searchExamples.forecastTask.space,
    ...world.searchExamples.forecastTask,
    reason: "Checking the forecast against the latest operating costs.",
    agent: "Scout",
    agentId: "scout",
    sponsor: "Alex Novak",
    group: "working",
    status: "working",
  },
] satisfies (Task & { space: string })[];

const reportedCheckpoints: Record<
  string,
  {
    headline: string;
    updatedMinutes: number;
    updatedAge: string;
    elapsed: string;
  }
> = {
  "T-22": {
    headline: "Compared both send dates",
    updatedMinutes: 840,
    updatedAge: "14 h",
    elapsed: "15 h",
  },
  "T-29": {
    headline: "Drafted the kit pages",
    updatedMinutes: 1440,
    updatedAge: "1 d",
    elapsed: "2 d",
  },
  "T-61": {
    headline: "Drafted the webinar invitation",
    updatedMinutes: 180,
    updatedAge: "3 h",
    elapsed: "4 h",
  },
  "T-62": {
    headline: "Checked Crew user limits",
    updatedMinutes: 7200,
    updatedAge: "5 d",
    elapsed: "50 min",
  },
  "T-65": {
    headline: "Drafted the Crew support macros",
    updatedMinutes: 360,
    updatedAge: "6 h",
    elapsed: "1 d",
  },
  "T-66": {
    headline: "Drafted the webinar follow-up",
    updatedMinutes: 240,
    updatedAge: "4 h",
    elapsed: "32 min",
  },
};

export function shelfCheckpoint(task: Task) {
  if (task.status === "working" && task.age && task.minutes !== undefined) {
    return {
      headline: task.reason,
      updatedMinutes: task.minutes,
      updatedAge: task.age,
      elapsed: `${String(task.key === "T-67" ? 32 : task.minutes + 18)} min`,
    };
  }
  return reportedCheckpoints[task.key];
}

function addPaneDetails(task: Task): Task {
  switch (task.key) {
    case "T-19":
      return { ...task, version: 2 };
    case "T-62":
    case "T-63":
    case "T-64":
      return { ...task, version: 1 };
    case "T-66":
      return { ...task, version: 1 };
    case "T-51":
      return {
        ...task,
        version: 1,
        result: launchWeek.name,
        deliveredOn: "Nov 23",
      };
    case "T-33":
      return {
        ...task,
        canceledBy: "Priya Nair",
        canceledReason: "The launch kit already has a partner brief.",
      };
    default:
      return task;
  }
}

const burstNames = [
  "Review launch email links",
  "Check the plan comparison",
  "Read the dispatcher's guide",
  "Collect screenshots",
  "Check Fleet copy",
  "Read the upgrade FAQ",
  "Review help center links",
  "Check the release checklist",
  "Read the webinar brief",
  "Collect Support notes",
  "Check the support handoff",
];

const recentWork = [
  [
    "Proofread webinar invitations",
    "Miles received the revised invitation.",
    120,
  ],
  ["Draft the upgrade FAQ", "Accepted the Crew and Fleet examples.", 320],
  ["Check the CRM audience filters", "Delivered the saved audience.", 500],
  ["Write the dispatch checklist", "Accepted the final checklist.", 1560],
  ["Update the onboarding map", "Delivered an updated handoff.", 1730],
  ["Crew launch support schedule", "Accepted the weekday rota.", 2040],
  ["Fleet follow-up copy", "Delivered two subject lines.", 3070],
  ["Gather the pricing sources", "Accepted the link list.", 4120],
  ["Prepare the demo workspace", "Accepted the finished example.", 5790],
  ["Draft trainer notes", "Delivered a first-round handout.", 7040],
] as const;

const sponsors = [
  ["Harbor", "Miles Carter"],
  ["Quill", "Priya Nair"],
  ["Lark", viewer],
  ["Scout", "Dana Brooks"],
  ["Tide", "Priya Nair"],
  ["Ledger", "Alex Novak"],
  ["Pixel", "Jordan Ellis"],
  ["Echo", "Remy Vale"],
] as const;

const workTypes = [
  ["Check the release links", "Reading the published help pages"],
  ["Compare the plan sheets", "Checking the Crew limit against the source"],
  ["Update handoff notes", "Drafting the handoff for Support"],
  ["Review webinar feedback", "Grouping answers by topic"],
  ["Check the activation email", "Verifying the next step reads clearly"],
] as const;

function doneTasks(): Task[] {
  return recentWork.map(([title, reason, minutes], index) => {
    const [agent, sponsor] = sponsors[index % 3] ?? sponsors[0];
    return {
      id: "T-" + String(710 + index),
      spaceId: "crew",
      key: "T-" + String(710 + index),
      title,
      reason,
      minutes,
      age:
        minutes < 1440
          ? String(Math.floor(minutes / 60)) + " h"
          : String(Math.floor(minutes / 1440)) + " d",
      agent,
      sponsor,
      goal: index % 3 === 0 ? undefined : index % 2 ? "G-1" : "G-5",
      group: "done",
      status: reason.startsWith("Accepted") ? "accepted" : "delivered",
    };
  });
}

const workAudiences = ["Crew", "Fleet", "Starter", "Support", "Ops"] as const;

const workLanguages = [
  "",
  " in German",
  " in French",
  " in Spanish",
  " in Polish",
] as const;

function workingTasks(length: number): Task[] {
  return Array.from({ length }, (_, index): Task => {
    const [agent, sponsor] = sponsors[index % sponsors.length] ?? sponsors[0];
    const [title, reason] = workTypes[index % workTypes.length] ?? workTypes[0];
    const round = Math.floor(index / workTypes.length);
    const audience =
      workAudiences[(index + round) % workAudiences.length] ?? "Crew";
    const language =
      workLanguages[
        Math.floor(round / workAudiences.length) % workLanguages.length
      ] ?? "";
    const minutes = Math.round(6 + index ** 1.35);
    return {
      id: "T-" + String(760 + index),
      recordId: `task-demo-generated-work-${String(index + 1)}`,
      spaceId: "crew",
      key: "T-" + String(760 + index),
      title: `${title} for ${audience}${language}`,
      reason,
      agent,
      sponsor,
      group: "working",
      status: "working",
      goal: index % 3 === 0 ? undefined : index % 2 ? "G-1" : "G-5",
      age:
        minutes < 60
          ? String(minutes) + " min"
          : String(Math.floor(minutes / 60)) + " h",
      minutes,
    };
  });
}

const partnerPricesAsk: Ask = {
  taskId: "T-701",
  spaceId: "crew",
  id: "T-701-question",
  recordId: "request-demo-partner-prices",
  kind: "answer",
  who: "release-notes-bot",
  verb: "asks",
  title: "Which partner prices go in the Crew release notes?",
  short: "Choose the partner prices",
  act: "Answer",
  answerer: world.worstCase.long.name,
  age: "59 min",
};

const worstCaseTasks: Task[] = [
  {
    id: "T-701",
    recordId: "task-demo-partner-release-notes",
    spaceId: "crew",
    key: "T-701",
    title: "Crew release notes for partners",
    reason: "Aleksandra needs to choose the partner prices",
    agent: partnerPricesAsk.who,
    sponsor: "Miles Carter",
    group: "waiting",
    status: "waiting",
    goal: "G-1",
    waiter: partnerPricesAsk.answerer,
    ask: partnerPricesAsk.title,
    requests: [partnerPricesAsk],
    age: "59 min",
    minutes: 59,
  },
  {
    id: "T-702",
    spaceId: "crew",
    key: "T-702",
    title: "Crew release notes for customers",
    reason: "Waiting for an answer about the upgrade date",
    agent: partnerPricesAsk.who,
    sponsor: "Miles Carter",
    group: "waiting",
    status: "waiting",
    goal: "G-1",
    age: "45 min",
    minutes: 45,
  },
  {
    id: "T-703",
    recordId: "task-demo-partner-product-update",
    spaceId: "crew",
    key: "T-703",
    title:
      "Έλεγχος εκδόσεων · Product update for Donaudampfschifffahrtsgesellschaftskapitäne",
    titleParts: [
      { text: "Έλεγχος εκδόσεων\u00a0·", lang: "el" },
      { text: " Product update for " },
      {
        text: "Donau\u00addampf\u00adschiff\u00adfahrts\u00adgesell\u00adschafts\u00adkapitäne",
        lang: "de",
      },
    ],
    reason: "Reading the Crew plan sheet",
    agent: world.worstCase.longNonLatinName,
    sponsor: "Wilhelmina Featherstonehaugh-Montgomery",
    group: "working",
    status: "working",
    goal: "G-1",
    age: "4 min",
    minutes: 4,
  },
];

const reviewTopics = [
  [
    "Annual invoice table",
    "Check annual license rates against the price list.",
  ],
  [
    "Support escalation checklist",
    "Verify response targets for enterprise accounts.",
  ],
  ["Onboarding email footer", "Confirm the help center link resolves cleanly."],
  [
    "Partner portal release notes",
    "Review trial length wording for team leads.",
  ],
  ["Account export CSV headers", "Confirm column labels match support macros."],
  [
    "Team renewal invoice PDF",
    "Check tax line alignment before customer send.",
  ],
  ["Plan comparison matrix", "Confirm member limits for Starter and Crew."],
  ["Admin audit log guide", "Verify retention examples before publishing."],
] as const;

const longReturnedReason =
  "Link to the Crew plan sheet from answer 9, verify the Starter and Fleet phone-support wording matches Support’s macro, and check every help center redirect before sharing.";

function scaledReviewTasks(): Task[] {
  const subjects = sponsors.slice(0, 3);
  return Array.from({ length: 41 }, (_, index): Task => {
    const [agentName, sponsor] =
      subjects[index % subjects.length] ?? sponsors[0];
    const [baseTitle, reason] =
      reviewTopics[index % reviewTopics.length] ?? reviewTopics[0];
    const suffix =
      index >= reviewTopics.length ? ` · batch ${String(index + 1)}` : "";
    const readerQueue = index < 20;
    const alt = index % 2 === 0;
    const waiter = readerQueue ? viewer : alt ? "Priya Nair" : "Miles Carter";
    const waiterId = readerQueue ? "elena" : alt ? "priya" : "miles";
    const minutes = readerQueue
      ? 7200 - index * 90
      : 12960 - (index - 20) * 480;
    const key = "T-" + String(800 + index);
    return {
      id: key,
      spaceId: "crew",
      key,
      title: `${baseTitle}${suffix}`,
      reason,
      agent: agentName,
      sponsor,
      group: "review",
      status: "to review",
      goal: index % 2 === 0 ? "G-1" : "G-5",
      waiter,
      waiterId,
      ask: reason,
      age: formats("en").age(minutes),
      minutes,
    };
  });
}

const extraSixReviews: Task[] = [
  {
    id: "T-69",
    spaceId: "crew",
    key: "T-69",
    title: "Landing page headline comparison",
    reason: "Confirm annual discount copy matches finance approval.",
    agent: "Quill",
    agentId: "quill",
    sponsor: "Miles Carter",
    group: "review",
    status: "to review",
    goal: "G-1",
    waiter: "Miles Carter",
    age: "45 min",
    minutes: 45,
  },
  {
    id: "T-70",
    spaceId: "crew",
    key: "T-70",
    title: "Partner FAQ redirect list",
    reason: "Check help URLs before publishing the launch index.",
    agent: "Lark",
    agentId: "lark",
    sponsor: viewer,
    group: "review",
    status: "to review",
    goal: "G-1",
    waiter: viewer,
    age: "12 min",
    minutes: 12,
  },
];

function initialTasks(worst: boolean, state: string): Task[] {
  if (state.startsWith("empty") && state !== "empty-column") return [];
  if (state === "ops-working") return [...otherSpaceTasks];
  const records = crewTasks
    .filter((task) => state !== "burst" || task.group !== "planned")
    .map((task) =>
      state === "burst" && task.agent === "Quill" && task.goal === "G-1"
        ? { ...task, burst: true }
        : task,
    )
    .map((task) =>
      state === "returned" && task.key === "T-19"
        ? {
            ...task,
            group: "returned" as const,
            status: "returned" as const,
            reason: secondReturn.words,
            reviewActor: secondReturn.who,
            reviewReason: secondReturn.words,
            version: secondReturn.version,
            waiter: undefined,
            ask: undefined,
          }
        : state.startsWith("reviews-") && task.key === "T-66"
          ? {
              ...addPaneDetails(task),
              reviewActor: undefined,
              age: undefined,
              minutes: undefined,
              reviewReason:
                state === "reviews-long-reason"
                  ? longReturnedReason
                  : task.reviewReason,
              reason:
                state === "reviews-long-reason"
                  ? longReturnedReason
                  : (task.reviewReason ?? task.reason),
            }
          : addPaneDetails(task),
    );
  if (state === "reviews-returned" || state === "reviews-single") {
    return [
      ...records,
      ...extraSixReviews.map((task) => addPaneDetails(task)),
    ].map((task) =>
      state === "reviews-single" && task.group === "review"
        ? { ...task, waiter: viewer }
        : task,
    );
  }
  if (state === "reviews-long-reason") return records;
  if (state === "reviews-41") {
    return [
      ...records.filter((task) => task.group !== "review"),
      ...scaledReviewTasks(),
    ];
  }
  if (state === "two-waiters") {
    const next: Ask = {
      taskId: "T-22",
      spaceId: "crew",
      id: "T-22-approval-copy",
      recordId: "request-demo-launch-support-contact",
      kind: "answer",
      who: "Harbor",
      verb: "asks",
      title: "Which support contact should appear in the launch email?",
      short: "Choose the support contact",
      act: "Answer",
      answerer: "Miles Carter",
      age: "14 h",
    };
    const first = records.find(({ key }) => key === "T-22");
    const index = records.findIndex(({ key }) => key === "T-22");
    if (first) records[index] = { ...first, requests: [sendDate, next] };
  }
  if (state === "result-fold") records.push({ ...foldReviewTask, version: 1 });
  if (state === "burst")
    records.push(
      ...burstNames.map((title, index): Task => ({
        id: "T-" + String(100 + index),
        spaceId: "crew",
        key: "T-" + String(100 + index),
        title,
        agent: "Quill",
        agentId: "quill",
        sponsor: "Priya Nair",
        reason: "Planned for the Crew launch",
        group: "planned",
        status: "planned",
        goal: "G-1",
        burst: true,
        origin: "planned",
      })),
    );
  if (state === "done-only")
    return [...records.filter((task) => task.group === "done"), ...doneTasks()];
  if (state === "empty-column")
    return records.filter(
      (task) => !["failed", "returned", "working"].includes(task.group),
    );
  if (state === "busy" && !worst) {
    return [...records, ...workingTasks(40 - records.length)];
  }
  if (!worst) return records;
  return [
    ...records.map((task) =>
      task.key === "T-22"
        ? {
            ...task,
            title:
              "Crew launch email plan for Donaudampfschifffahrtsgesellschaft and Северо-Западная диспетчерская служба",
            titleParts: [
              { text: "Crew launch email plan for " },
              {
                text: "Donau\u00addampf\u00adschiff\u00adfahrts\u00adgesell\u00adschaft",
                lang: "de",
              },
              { text: " and " },
              { text: "Северо-Западная диспетчерская служба", lang: "ru" },
            ],
          }
        : task,
    ),
    ...worstCaseTasks,
    ...workingTasks(
      state === "worst-case-paged"
        ? workTypes.length * workAudiences.length * workLanguages.length
        : 36,
    ),
  ];
}

export function goalName(key: Task["goal"], space = "crew") {
  return (
    world.goals.find((goal) => goal.space === space && goal.key === key)
      ?.name ?? "Unfiled"
  );
}

export const crewAgentNames = world.agents
  .filter(({ space }) => space === "crew")
  .map(({ name }) => name);

export type TaskAuthority = {
  id?: string;
  name: string;
  role: "Owner" | "Admin" | "Contributor" | "Viewer";
  writable: boolean;
};

type TaskResultDecision = {
  verdict: Verdict;
  reason?: string;
  details?: DecisionDetails;
  actor: string;
  at: string;
  ownAgentWork: boolean;
  receipt?: Pick<EarlierVerdict, "when" | "words" | "channel">;
};

type TaskResultChange = {
  decision?: TaskResultDecision;
  priorVerdicts?: readonly (EarlierVerdict &
    Partial<Pick<TaskResultDecision, "at" | "verdict">>)[];
  tested?: readonly Tested[];
};

export type TaskResultVersions = Partial<Record<number, TaskResultChange>>;
export type TaskResultHistory = Partial<Record<string, TaskResultVersions>>;

export function withTaskResult(
  history: TaskResultHistory,
  href: string,
  version: number,
  change: TaskResultChange,
): TaskResultHistory {
  const versions = history[href];
  return {
    ...history,
    [href]: {
      ...versions,
      [version]: { ...versions?.[version], ...change },
    },
  };
}

export function taskVerdictReason(details?: DecisionDetails) {
  if (details?.reason !== undefined) return details.reason;
  switch (details?.reasonChoice) {
    case "not_needed":
      return "Not needed";
    case "wrong_approach":
      return "Wrong approach";
    case "duplicate":
      return details.reasonText
        ? `Duplicate of ${details.reasonText}`
        : undefined;
  }
}

export function webTaskVerdict(
  verdict: Verdict,
  actor: string,
  sponsor: string,
  reason?: string,
  details?: DecisionDetails,
): TaskResultDecision {
  const choice = details?.reasonChoice;
  const normalized =
    choice === "unneeded"
      ? "not_needed"
      : choice === "approach"
        ? "wrong_approach"
        : choice;
  const recordedDetails =
    details && choice !== normalized
      ? { ...details, reasonChoice: normalized }
      : details;
  return {
    verdict,
    actor,
    reason: reason ?? taskVerdictReason(recordedDetails),
    ...(recordedDetails && { details: recordedDetails }),
    at: new Date().toISOString(),
    ownAgentWork: verdict === "accepted" && actor === sponsor,
  };
}

export function taskVerdictPartyMark({
  actor,
  ownAgentWork,
}: Pick<TaskResultDecision, "actor" | "ownAgentWork">) {
  return ownAgentWork
    ? `${actor.split(" ")[0] ?? actor}’s own agent’s work`
    : undefined;
}

export function taskVerdictHistory(
  decision: TaskResultDecision,
  version: number,
  id: string,
): EarlierVerdict & Pick<TaskResultDecision, "at" | "verdict"> {
  const verb =
    decision.verdict === "changes"
      ? "Returned"
      : decision.verdict === "accepted"
        ? "Accepted"
        : "Declined";
  return {
    id,
    at: decision.at,
    verdict: decision.verdict,
    who: decision.actor,
    version,
    when:
      decision.receipt?.when ??
      new Intl.DateTimeFormat("en-US", {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "numeric",
        timeZone: "UTC",
      }).format(new Date(decision.at)),
    words:
      decision.receipt?.words ??
      [
        `${verb} v${String(version)}`,
        decision.reason,
        taskVerdictPartyMark(decision),
      ]
        .filter(Boolean)
        .join(" · "),
    channel: decision.receipt?.channel ?? "on the web",
  };
}

export function withTaskVerdict(
  saved: TaskResultHistory,
  task: Task,
  decision: TaskResultDecision,
): TaskResultHistory {
  const { href, version } = task;
  if (!href || version === undefined) return saved;
  const history = href.startsWith(
    routePath("tasks", { namespace: "rowanfield", space: "crew" }) + "/",
  )
    ? crewTaskResultHistory(saved)
    : saved;
  const previous = history[href]?.[version];
  const earlier = previous?.priorVerdicts ?? [];
  const id = `${href}:${String(version)}:${String(earlier.length)}`;
  let prior: NonNullable<TaskResultChange["priorVerdicts"]>[number] | undefined;
  if (previous?.decision) {
    prior = taskVerdictHistory(previous.decision, version, id);
  } else if (task.reviewActor) {
    const actor = task.reviewActor;
    if (task.status === "accepted") {
      prior = {
        id,
        who: actor,
        version,
        when: "",
        words: [
          `Accepted v${String(version)}`,
          task.reviewReason,
          taskVerdictPartyMark({ actor, ownAgentWork: actor === task.sponsor }),
        ]
          .filter(Boolean)
          .join(" · "),
        channel: "",
      };
    } else if (task.status === "returned" && task.reviewReason) {
      prior =
        task.key === "T-19" &&
        actor === secondReturn.who &&
        task.reviewReason === secondReturn.words
          ? {
              ...secondReturn,
              id,
              at: "2026-11-25T11:00:00Z",
              verdict: "changes",
            }
          : {
              id,
              who: actor,
              version,
              when: "",
              words: task.reviewReason,
              channel: "",
            };
    }
  }
  return withTaskResult(history, href, version, {
    decision,
    priorVerdicts: prior ? [prior, ...earlier] : earlier,
  });
}

export function crewTaskResultHistory(
  saved: TaskResultHistory = {},
): TaskResultHistory {
  const returned = (
    actor: string,
    at: string,
    reason: string,
    receipt?: TaskResultDecision["receipt"],
  ): TaskResultDecision => ({
    verdict: "changes",
    actor,
    reason,
    at,
    ownAgentWork: false,
    receipt,
  });
  const webinar = crewTasks.find(({ key }) => key === "T-66");
  const fixture: TaskResultHistory = {
    "/rowanfield/crew/tasks/T-19": {
      1: {
        decision: returned(
          firstReturn.who,
          firstReturn.at,
          firstReturn.words,
          firstReturn,
        ),
      },
    },
    "/rowanfield/crew/tasks/T-66": {
      1: {
        decision: returned(
          requiredFixture(webinar?.reviewActor, "Webinar reviewer"),
          "2026-11-25T08:00:00Z",
          requiredFixture(webinar?.reviewReason, "Webinar return reason"),
        ),
      },
    },
    "/rowanfield/crew/tasks/T-74": {
      1: {
        decision: returned(
          "Elena Ortiz",
          "2026-10-23T12:00:00Z",
          "Include the EU checklist in the handover.",
        ),
      },
      [supportHandoverReturn.version]: {
        decision: returned(
          supportHandoverReturn.who,
          supportHandoverReturn.at,
          supportHandoverReturn.words,
          {
            ...supportHandoverReturn,
            when: `${supportHandoverReturn.when}, ${supportHandoverReturn.time}`,
          },
        ),
      },
    },
    "/rowanfield/crew/tasks/T-77": {
      1: {
        priorVerdicts: [
          taskVerdictHistory(
            returned(
              "Priya Nair",
              "2026-10-16T12:00:00Z",
              "Check every launch asset.",
            ),
            1,
            "readiness-return",
          ),
        ],
      },
    },
  };
  const result = { ...saved };
  for (const [href, versions] of Object.entries(fixture)) {
    result[href] = {
      ...versions,
      ...Object.fromEntries(
        Object.entries(saved[href] ?? {}).map(([version, change]) => [
          version,
          { ...versions?.[Number(version)], ...change },
        ]),
      ),
    };
  }
  return result;
}

export function reviewPermissions(task: Task, authority?: TaskAuthority) {
  const mayReview = Boolean(
    authority?.writable &&
    authority.role !== "Viewer" &&
    task.version !== undefined &&
    ["to review", "returned", "delivered", "accepted"].includes(task.status),
  );
  const ownContributorResult =
    authority?.role === "Contributor" && authority.name === task.sponsor;
  return {
    mayReview,
    mayAccept: mayReview && task.status !== "accepted" && !ownContributorResult,
  };
}

export function mayGiveTaskVerdict(
  task: Task,
  authority: TaskAuthority,
  verdict: Verdict,
  version: number,
  reason?: string,
) {
  const { mayReview, mayAccept } = reviewPermissions(task, authority);
  return (
    task.version === version &&
    mayReview &&
    (verdict === "accepted"
      ? mayAccept
      : verdict === "changes"
        ? task.status !== "returned" && !!reason?.trim()
        : validTaskVerdictReason(reason, task.key))
  );
}

export function applyVerdict(
  task: Task,
  verdict: Verdict,
  authority: TaskAuthority,
  reason?: string,
): Task {
  const reader = authority.name;
  const word = verdict === "changes" ? "returned" : verdict;
  const next: Task = {
    ...task,
    group: verdict === "changes" ? "returned" : "done",
    status: word,
    reviewActor: reader,
    reviewReason: reason,
    reason:
      reason ??
      `${String(reader.split(" ")[0])} ${word} v${String(task.version ?? 1)}`,
    waiter: undefined,
  };
  return { ...next, ...reviewPermissions(next, authority) };
}

export function taskWithRecordedVerdict(
  task: Task,
  history: TaskResultHistory | undefined,
  authority: TaskAuthority,
): Task {
  const decision =
    task.href && task.version !== undefined
      ? history?.[task.href]?.[task.version]?.decision
      : undefined;
  if (!decision) return task;
  const decided = applyVerdict(
    task,
    decision.verdict,
    {
      ...authority,
      name: decision.actor,
    },
    decision.reason,
  );
  return { ...decided, ...reviewPermissions(decided, authority) };
}

export function sponsorQuestionId(task: Task, index: number) {
  return task.key + ":sponsor:" + String(index + 1);
}

export function cancellationAge(at: number) {
  const minutes = Math.max(0, Math.floor((Date.now() - at) / 60_000));
  return {
    minutes,
    age: minutes === 0 ? "Just now" : `${String(minutes)} min`,
  };
}

export function sponsorTaskQuestion(id: string) {
  return id.includes(":sponsor:");
}

export function pendingTaskRequests(
  task: Task,
): readonly Pick<
  Ask,
  "id" | "recordId" | "title" | "answerer" | "answererId" | "version"
>[] {
  if (task.group === "waiting" || task.group === "working")
    return task.requests ?? [];
  const questions =
    task.requests?.filter(({ id }) => sponsorTaskQuestion(id)) ?? [];
  if (task.group !== "review" || !task.waiter) return questions;
  return [
    {
      id: taskReviewRequestId(task),
      title: `Review ${task.title}`,
      answerer: task.waiter,
    },
    ...questions,
  ];
}

export function taskReviewRequestId(task: TaskRequestOrigin) {
  const version = `review-${String(task.version)}`;
  return task.reviewAskedBy ? `${version}-person` : version;
}

type TaskRequestOrigin = Task & {
  reviewAskedBy?: string;
  reviewWithdrawn?: true;
};

export function withdrawTaskReview(task: Task): TaskRequestOrigin {
  return {
    ...task,
    group: "done",
    status: "delivered",
    waiter: undefined,
    ask: undefined,
    passedOn: undefined,
    reviewWithdrawn: true,
  };
}

export function taskReviewWasWithdrawn(task: TaskRequestOrigin | undefined) {
  return task?.reviewWithdrawn === true;
}

export function taskReviewAsker(task: TaskRequestOrigin) {
  return task.reviewAskedBy ?? task.agent;
}

export function askForTaskReview(
  task: Task,
  reviewer: string,
  asker: string,
): TaskRequestOrigin {
  return {
    ...task,
    status: "to review",
    group: "review",
    waiter: reviewer,
    ask: `Review version ${String(task.version)}`,
    reviewAskedBy: asker,
  };
}

export function taskRequestKey(task: Task, requestId: string) {
  const recordId = task.requests?.find(({ id }) => id === requestId)?.recordId;
  return task.recordId && recordId
    ? storyRequestRecordKey(task.spaceId, task.recordId, recordId)
    : `${task.key}:${requestId}`;
}

function taskFixtureDetails(
  task: Task,
  space: string,
  authority?: TaskAuthority,
): Task {
  const actor = agent(task.agent);
  return {
    ...task,
    href: taskAddress({ key: task.key, space }),
    agentInfo: actor && { tint: actor.tint, harness: actor.harness },
    ...reviewPermissions(task, authority),
    goalLabel: task.goal && goalName(task.goal, space),
    checkpoint: shelfCheckpoint(task),
  };
}

export function listTaskFixtures(
  state: string,
  authority?: TaskAuthority,
  addressedSpace?: string,
) {
  const space = addressedSpace ?? (state === "ops-working" ? "ops" : "crew");
  const scoped =
    addressedSpace && space !== "crew"
      ? world.tasks
          .filter((task) => task.space === space)
          .map((source): Task => {
            const detailed = otherSpaceTasks.find(
              (task) => task.key === source.key && task.space === space,
            );
            if (detailed) return detailed;
            const states = {
              Working: "working",
              Waiting: "waiting",
              Done: "done",
              Failed: "failed",
              Planned: "planned",
              Quiet: "quiet",
              "To review": "to review",
              Delivered: "delivered",
            } as const satisfies Record<typeof source.state, Task["status"]>;
            const status = states[source.state];
            return {
              id: source.key,
              recordId: source.id,
              spaceId: source.space,
              key: source.key,
              title: source.title,
              reason: source.now,
              agent: source.agent,
              sponsor: agent(source.agent)?.sponsor ?? "",
              status,
              group:
                status === "quiet"
                  ? "failed"
                  : status === "working" ||
                      status === "waiting" ||
                      status === "planned"
                    ? status
                    : "done",
              age: source.age,
              goal:
                "goal" in source
                  ? world.goals.find(
                      (g) => g.space === space && g.name === source.goal,
                    )?.key
                  : undefined,
            };
          })
      : initialTasks(state.startsWith("worst-case"), state);
  return scoped.map((task) => taskFixtureDetails(task, space, authority));
}

export function fixtureState(task: TaskRequestOrigin) {
  if (
    task.key === "T-51" &&
    task.version === 1 &&
    task.result === launchWeek.name
  )
    return "delivered";
  if (task.status === "returned") return "returned";
  if (
    task.group === "review" ||
    task.reviewWithdrawn ||
    task.status === "accepted" ||
    task.status === "declined"
  )
    return "review";
  if (task.status === "waiting") return "waiting";
  if (task.status === "failed") return "failed";
  if (task.status === "quiet") return "working-quiet";
  if (task.status === "planned") return "planned";
  if (task.status === "delivered") return "delivered";
  if (task.status === "canceled") return "canceled";
  return task.key === "T-41" ? "working-steps" : "working";
}

export function recordScene(
  task: Task,
  reader: string,
  space: string,
  canonical?: Scene,
): Scene {
  const ask =
    task.group === "waiting"
      ? task.requests?.[0]
      : task.group === "review" && task.waiter
        ? task.key === "T-19"
          ? { ...review, answerer: task.waiter ?? review.answerer }
          : {
              taskId: task.id,
              spaceId: task.spaceId,
              id: task.key + "-review",
              kind: "verdict" as const,
              who: taskReviewAsker(task),
              verb: "asks",
              title: task.ask ?? task.reason,
              short: task.ask ?? task.reason,
              act: "Open review",
              answerer: task.waiter,
              age: task.age,
            }
        : task.group === "failed"
          ? canonical?.ask
          : undefined;
  const kind: Scene["kind"] =
    task.status === "failed"
      ? "failed"
      : task.status === "delivered"
        ? "delivered"
        : task.status === "planned"
          ? "planned"
          : task.status === "canceled"
            ? "canceled"
            : task.result
              ? "result"
              : "now";
  const tone: Scene["tone"] =
    task.status === "working"
      ? "live"
      : task.status === "failed"
        ? "off"
        : task.group === "done" && task.status !== "declined"
          ? "ok"
          : task.group === "waiting" || task.group === "review"
            ? "wait"
            : task.group === "returned"
              ? "risk"
              : "quiet";
  const goal =
    task.goal &&
    world.goals.find(
      ({ key, space: goalSpace }) => key === task.goal && space === goalSpace,
    );
  const age =
    task.canceledAt === undefined
      ? task.age
      : cancellationAge(task.canceledAt).age;
  const facts: Scene["facts"] = [
    ...(goal
      ? [
          {
            id: "goal",
            label: "Goal",
            value: task.goalLabel ?? goal.name,
            href: `${orgPath}/${space}/goals/${goal.key}`,
          },
        ]
      : [{ id: "goal", label: "Goal", value: "Unfiled" }]),
    ...(task.version !== undefined
      ? [{ id: "version", label: "Version", value: String(task.version) }]
      : []),
    { id: "agent", label: "Agent", value: task.agent, who: task.agent },
    { id: "sponsor", label: "For", value: task.sponsor, who: task.sponsor },
    ...(task.passedOn
      ? [{ id: "passed-on", label: "Passed on", value: task.passedOn }]
      : []),
    ...(task.requestAssignment
      ? [
          {
            id: "request-assignment",
            label: "Assignment",
            value: task.requestAssignment,
          },
        ]
      : []),
    ...(age && (!ask || task.group === "failed") && task.status !== "quiet"
      ? [
          {
            id: "age",
            label: "Last change",
            value: longAge(age) ?? age,
          },
        ]
      : []),
    ...(task.steps ? [{ id: "steps", label: "Steps", value: task.steps }] : []),
    ...(task.incomplete
      ? [{ id: "record", label: "Record", value: "Incomplete" }]
      : []),
    ...(task.reviewTag
      ? [{ id: "review", label: "Review", value: task.reviewTag }]
      : []),
  ];
  return {
    ...canonical,
    id: task.id,
    spaceId: task.spaceId,
    key: task.key,
    title: task.title,
    kind,
    status: task.status,
    tone,
    comments: canonical?.comments ?? 0,
    space,
    viewer: reader,
    agent: task.agent,
    sponsor: task.sponsor,
    word: statusWord(task, reader),
    why:
      task.status === "returned"
        ? (task.reviewReason ?? task.reason)
        : task.status === "delivered" && task.deliveredOn
          ? `To ${task.sponsor.split(" ")[0] ?? task.sponsor}, ${task.deliveredOn}`
          : task.reason,
    facts,
    ask: ask && { ...ask, taskId: task.id, spaceId: task.spaceId },
    statusBy: task.canceledBy ?? task.reviewActor ?? canonical?.statusBy,
    noReviewerReason:
      task.status === "delivered" ? canonical?.noReviewerReason : undefined,
  };
}

export function recordAnswer(task: Task, id: string): Task {
  if (
    sponsorTaskQuestion(id) ||
    (task.group === "working" &&
      task.requests?.some((request) => request.id === id))
  )
    return {
      ...task,
      requests: task.requests?.filter((request) => request.id !== id),
    };
  if (
    task.group !== "waiting" ||
    !task.requests?.some((request) => request.id === id)
  ) {
    return task;
  }
  const requests = task.requests.filter((request) => request.id !== id);
  const next = requests[0];
  return {
    ...task,
    requests,
    group: next ? "waiting" : "working",
    status: next ? "waiting" : "working",
    waiter: next?.answerer,
    ask: next?.title,
    age: next?.age ?? task.age,
    reason:
      next?.title ??
      (id === sendDate.id ? "Send date confirmed" : "Answer recorded"),
  };
}

export function addressedTask(
  href: string,
  authority: TaskAuthority,
  records?: readonly Task[],
) {
  const [, space, key] = href.match(/\/([^/]+)\/tasks\/([^/?#]+)/u) ?? [];
  if (!space || !key) return undefined;
  const destination = href.split(/[?#]/, 1)[0];
  const supplied = records?.find((task) => task.href === destination);
  const task =
    supplied ??
    (world.spaces.some((item) => item.id === space)
      ? listTaskFixtures(
          space === "ops" ? "ops-working" : "default",
          authority,
          space,
        ).find((item) => item.key === key)
      : undefined);
  if (task) return { task, space };
  if (destination === crewRuleSupportTask.href)
    return { space, task: crewRuleSupportTask };
  const example = searchTaskFixtures.find(
    (item) => taskAddress(item) === destination,
  );
  return (
    example && { task: taskFixtureDetails(example, space, authority), space }
  );
}
