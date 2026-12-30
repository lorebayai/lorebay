import { sampleBases } from "./ways-in";
import { matchRoute, routePath } from "../routes";
import {
  sampleRequestChat,
  sampleRequestConnections,
  type RequestChatConnection,
} from "./request-chat";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import { historyEventId, historySample } from "./spaces-shared";
import type { RoadActor } from "@lorebay/ui/goal-live-road";
import type {
  GoalLiveViewProps,
  StandingLive,
} from "../views/spaces/outlines/goal-live-view/view-model";
import { standingGrid } from "./standing-grid";
import { requests } from "./inbox";
import {
  goalHref as primaryGoalHref,
  goalSample,
  standingPeriodWords,
} from "./goal";
import { wordsOf } from "./goal-words";
import { requested } from "./task-documents";
import { tested } from "./task-rows";
import { requestHref, type Request } from "../views/spaces/requests/request";
import type { FileThumbnailPreview } from "@lorebay/ui/file-thumbnail";
import { world } from "@lorebay/ui/story-data";
import type {
  Ask,
  Chapter,
  Check,
  ChapterEvent,
  Decision,
  GoalChapterEvent,
  PlanTask,
  Scene as GoalScene,
  ScopedChapter,
  ScopedThing,
  Step,
  Thing,
} from "../views/spaces/outlines/goal-live-view/records";

type AttributedThing = Thing & { authorId?: string };
type SampleChapter = Omit<Chapter, "things"> &
  Pick<ScopedChapter, "periodNumber" | "events"> & {
    things: readonly AttributedThing[];
  };
type Scene = Omit<GoalScene, "chapters" | "spaceId"> & {
  chapters: readonly SampleChapter[];
};

function scopeChapter(chapter: SampleChapter, spaceId: string): ScopedChapter {
  return {
    ...chapter,
    things: chapter.things.map((thing) => ({
      ...thing,
      spaceId: thing.href
        ? (matchRoute(new URL(thing.href, sampleBases.web).pathname)?.params
            .space ?? spaceId)
        : spaceId,
    })),
  };
}

function scopeScene(scene: SampleScene): PublishedScene {
  const match = matchRoute(new URL(scene.goalHref, sampleBases.web).pathname);
  const spaceId = fixture(match?.params.space);
  const id = scene.decisionScope.goalId;
  const rebind = (ask: Ask): Ask => ({ ...ask, goalId: id });
  return {
    ...scene,
    id,
    spaceId,
    asks: scene.asks.map(rebind),
    otherAsks: scene.otherAsks?.map(rebind),
    confirmation: scene.confirmation && {
      ...scene.confirmation,
      request: scene.confirmation.request && rebind(scene.confirmation.request),
    },
    chapters: scene.chapters.map((chapter) => scopeChapter(chapter, spaceId)),
  };
}

function fixture<T>(record: T | null | undefined): T {
  if (record === undefined || record === null)
    throw new Error("Missing live view fixture");
  return record;
}

const standingStories = {
  standing: "Standing goal live view",
  "standing-fourteen": "Standing goal with fourteen periods",
  "standing-history": "Standing goal History",
  "standing-dropped": "Dropped standing goal",
  "standing-reopened": "Reopened standing goal",
  "standing-outline": "Standing goal Outline",
  "standing-phone": "Standing goal Outline on a phone",
  "standing-grid": "Standing goal period grid",
  "standing-grid-phone": "Standing goal period grid on a phone",
  "standing-catch-up": "Standing goal catch-up after 13 days",
  "standing-catch-up-missing":
    "Standing goal catch-up with missing update open",
} as const;

type GoalLiveExample =
  | "after"
  | "waiting"
  | "quiet"
  | "overview"
  | "detail"
  | "older"
  | "selected"
  | "task"
  | "waiting-other"
  | "payment"
  | "payment-gate"
  | "result"
  | "question"
  | "held-pick"
  | "answer-race"
  | "fifty"
  | "two-hundred"
  | "history-at-scale"
  | "catch-up"
  | "catch-up-request"
  | "catch-up-chapter"
  | "catch-up-exception"
  | "catch-up-no-update"
  | "catch-up-all-seen"
  | "catch-up-worst"
  | "achievement-motion"
  | "offline-cached"
  | "paused-update"
  | "done"
  | "finished"
  | "claimed-done"
  | "confirm-focused"
  | "claimed-focused"
  | "done-viewer"
  | "dropped"
  | "reopened"
  | "first"
  | "before-plan"
  | "unassigned"
  | "paused"
  | "revised"
  | "out-of-plan"
  | "proposed"
  | "suggest"
  | "sent"
  | "picked-up"
  | "understood"
  | "addressed"
  | "addressed-without-read-back"
  | "addressed-with-decision"
  | "withdrawn"
  | "corrected"
  | "outdated"
  | "viewer"
  | "history"
  | "loading"
  | "not-found"
  | "no-access"
  | "offline"
  | "read-only"
  | "moved"
  | "archived"
  | "removed"
  | "old-version"
  | "kept-version"
  | "outline"
  | "canvas-fit"
  | "blocked"
  | "zero-chapters"
  | "one-chapter"
  | "three-chapters"
  | "twelve-chapters"
  | "thirty-nine-chapters"
  | "no-next"
  | "one-next"
  | "seven-next"
  | "one-check"
  | "three-checks"
  | "nine-checks"
  | "no-requests"
  | "one-request"
  | "nine-requests"
  | "four-agents"
  | "worst";

const goalHref = primaryGoalHref;
const planSheetHref = `${goalHref}/live?at=2#r-sheet`;
const resultHref =
  routePath("task", { namespace: "rowanfield", space: "crew", key: "T-19" }) +
  "#result";
const blockedRecordId = "r-42";

export function goalDecisionRecordId(askId: string) {
  return askId === "blocked" ? blockedRecordId : `d-${askId}`;
}
const agents = world.agents.filter(({ name }) =>
  ["Harbor", "Tide", "Quill", "Scout"].includes(name),
);

const sheet: FileThumbnailPreview = {
  kind: "sheet",
  rows: 4,
  cols: 3,
  cells: [
    ["Plan", "Users", "Phone"],
    ["Starter", "5", "No"],
    ["Crew", "25", "No"],
    ["Fleet", "100", "Yes"],
  ],
};
const faq: FileThumbnailPreview = {
  kind: "md",
  head: "Crew FAQ",
  lines: [
    "Crew includes up to 25 users.",
    "Phone support is included with Fleet.",
    "You can change plans at any time.",
  ],
};
const launchEmail: FileThumbnailPreview = {
  kind: "md",
  head: "Meet the Crew plan",
  lines: [
    "Hi there,",
    "Crew gives your whole team one schedule.",
    "It includes up to 25 users.",
  ],
};
const fleetEmail: FileThumbnailPreview = {
  kind: "md",
  head: "What Fleet adds",
  lines: [
    "Hi there,",
    "Fleet includes phone support.",
    "Nothing about your plan changes.",
  ],
};

const checks: readonly Check[] = [
  {
    id: "limits",
    key: "C-1",
    name: "Plan limits match the shipped plan sheet",
    state: "failed",
    words: "Failed · Priya Nair, Nov\u00a020",
    decidedBy: "Priya Nair",
    evidence: {
      name: "Crew plan sheet",
      source: "Priya Nair",
      href: planSheetHref,
    },
  },
  {
    id: "assets",
    key: "C-2",
    name: "Eight launch assets checked",
    state: "says",
    words: "Harbor says it passes",
    claimedBy: "Harbor",
  },
  {
    id: "clear",
    key: "C-3",
    name: "Clear for non-technical buyers",
    state: "unchecked",
    words: "Not checked · You decide",
    decidedBy: "Elena Ortiz",
    viewerDecides: true,
  },
];

const event = (
  kind: ChapterEvent["kind"],
  key: string,
  revision: number,
  name: string,
  line: string,
  date: string,
  who = "Harbor",
  links?: readonly string[],
  facts?: Pick<GoalChapterEvent, "detail" | "health" | "authorId">,
): GoalChapterEvent => ({
  kind,
  key,
  revision,
  name,
  line,
  date,
  who,
  links,
  authorId: "harbor",
  ...facts,
});

const checklist: SampleChapter = {
  id: "ch1",
  name: "The launch checklist is in place",
  dates: "Nov 3–13",
  by: "Harbor",
  tasksDone: 1,
  notes: 2,
  plan: "Plan set",
  tasksOpen: 7,
  spend: "$2.10 as of Nov 13, 4:30 PM",
  events: [
    event(
      "terms",
      "G-1",
      1,
      "Terms version 1",
      "Elena Ortiz approved the Dec 10 deadline and three checks.",
      "Nov 3",
      "Elena Ortiz",
      undefined,
      { authorId: "elena" },
    ),
    event(
      "pursuit",
      "G-1",
      1,
      "Harbor took up Crew launch",
      "Miles Carter sponsors the pursuit.",
      "Nov 3",
    ),
    event(
      "plan",
      "P-1",
      1,
      "Plan revision 1",
      "+8 · 0 moved · 0 dropped. Start with limits, launch copy and a buyer read-through.",
      "Nov 3",
    ),
    event(
      "update",
      "U-1",
      1,
      "The launch checklist is in place",
      "On track · Plan revision 1 · Next: ship the plan sheet. Update due Nov 20.",
      "Nov 13",
      "Harbor",
      ["d-sheet"],
      {
        health: "onTrack",
        detail: {
          lead: "On track · Plan revision 1 · Next: ship the plan sheet.",
          excerpt: "Update due Nov 20.",
        },
      },
    ),
  ],
  things: [
    {
      id: "d-sheet",
      kind: "decided",
      title: "Plan limits come from the plan sheet",
      line: "Priya Nair decided",
      who: "Priya Nair",
      authorId: "priya",
      date: "Nov 4",
      key: "D-1",
      revision: 1,
      check: "limits",
      links: ["r-sheet", "f-limits"],
    },
    {
      id: "x-one",
      kind: "dead-end",
      title: "One email for every plan",
      line: "Fleet buyers need phone support spelled out",
      who: "Harbor",
      date: "Nov 5",
      key: "D-2",
      revision: 1,
      supersededBy: "Crew and Fleet send together",
      check: "assets",
      links: ["d-together"],
    },
    {
      id: "d-plain",
      kind: "decided",
      title: "Write for owners, not engineers",
      line: "You decided",
      who: "Elena Ortiz",
      authorId: "elena",
      date: "Nov 6",
      key: "D-3",
      revision: 1,
      check: "clear",
      links: ["s-read"],
    },
    {
      id: "d-together",
      kind: "decided",
      title: "Crew and Fleet send together",
      line: "Miles Carter decided",
      who: "Miles Carter",
      authorId: "miles",
      date: "Nov 12",
      key: "D-4",
      revision: 1,
      check: "assets",
      links: ["x-one", "r-faq", "t-22"],
    },
  ],
};

function withCatchUpOutcome(
  thing: AttributedThing,
  catchUpOutcome:
    | "result-delivered-after-return"
    | "result-returned"
    | "result-reviewed"
    | "question-answered",
) {
  return { ...thing, catchUpOutcome };
}

const disagree: SampleChapter = {
  id: "ch2",
  name: "The plan sheet and pricing page disagree",
  dates: "Nov 14–20",
  by: "Harbor",
  tasksDone: 1,
  notes: 1,
  tasksFailed: 1,
  tasksOpen: 6,
  plan: "Plan changed: +0 · 1 moved",
  spend: "$6.80 as of Nov 20, 5:10 PM",
  events: [
    event(
      "plan",
      "P-2",
      2,
      "Plan revision 2",
      "+0 · 1 moved · 0 dropped. Check the published limits after the sheet ships.",
      "Nov 15",
    ),
    event(
      "round",
      "RND-4",
      1,
      "Checking the published limits",
      "The plan sheet is shipped. I’m checking the copy against it.",
      "Nov 17",
      "Harbor",
      ["r-sheet"],
    ),
    event(
      "check",
      "C-1",
      1,
      "Plan limits check failed",
      "The user limit and phone support differ from the sheet.",
      "Nov 20",
      "Priya Nair",
      ["r-sheet", "f-limits"],
      { authorId: "priya" },
    ),
    event(
      "update",
      "U-2",
      1,
      "The plan sheet and pricing page disagree",
      "Off track · Plan revision 2 · Priya found a mismatch. Next: correct the limits. Update due Nov 24.",
      "Nov 20",
      "Harbor",
      ["r-sheet", "f-limits"],
      {
        health: "offTrack",
        detail: {
          lead: "Off track · Plan revision 2 · Priya found a mismatch.",
          excerpt: "Next: correct the limits. Update due Nov 24.",
        },
      },
    ),
  ],
  things: [
    withCatchUpOutcome(
      {
        id: "r-sheet",
        kind: "made",
        title: "Crew plan sheet",
        line: "Returned once, then shipped",
        who: "Harbor",
        date: "Nov 14",
        key: "T-18",
        revision: 2,
        check: "limits",
        state: "shipped",
        usedBy: "Harbor",
        files: [
          { name: "crew-plan-sheet.csv", kind: "Spreadsheet", preview: sheet },
        ],
        links: ["f-limits", "d-sheet"],
      },
      "result-delivered-after-return",
    ),
    {
      id: "f-assets",
      kind: "checked",
      title: "Eight launch assets checked",
      line: "Harbor says it passes",
      who: "Harbor",
      date: "Nov 19",
      check: "assets",
      key: "C-2",
      revision: 1,
      state: "says",
      evidence: "No evidence linked",
      links: ["r-faq"],
    },
    {
      id: "f-limits",
      kind: "checked",
      title: "Plan limits match the shipped plan sheet",
      line: "Failed · Priya Nair",
      who: "Priya Nair",
      authorId: "priya",
      date: "Nov 20",
      check: "limits",
      key: "C-1",
      revision: 1,
      state: "failed",
      quote: "The user limit and phone support differ from the sheet.",
      evidence: "The published limits differ from Crew plan sheet.",
      links: ["r-sheet", "r-faq", "s-recheck"],
    },
    {
      id: "t-29",
      kind: "stopped",
      title: "Crew launch preview",
      line: "Can’t open crew-launch-preview.key",
      who: "Harbor",
      date: "Nov 20",
      key: "T-29",
      revision: 1,
      links: ["s-pdf"],
    },
  ],
};

const correcting: SampleChapter = {
  id: "ch3",
  name: "Plan-sheet correction is underway",
  dates: "Nov 21–24",
  by: "Harbor",
  tasksDone: 0,
  notes: 3,
  plan: "Plan changed: +2 · 1 moved",
  tasksOpen: 8,
  spend: "$12.20 as of Nov 24, 4:45 PM",
  events: [
    event(
      "read-back",
      "S-4",
      1,
      "Read back: correct the published limits first",
      "You want the limits checked before the launch email is scheduled.",
      "Nov 21",
      "Harbor",
      ["f-limits"],
    ),
    event(
      "plan",
      "P-3",
      3,
      "Plan revision 3",
      "+2 · 1 moved · 0 dropped. Correct the published limits before the launch email goes out.",
      "Nov 21",
      "Harbor",
      ["s-publish", "s-recheck"],
    ),
    event(
      "update",
      "U-3",
      1,
      "Plan-sheet correction is underway",
      "Off track · Plan revision 3 · The correction is ready to review. Next: line up the Help center copy. Update due Dec 1.",
      "Nov 24",
      "Harbor",
      ["r-faq", "f-limits"],
      {
        health: "offTrack",
        detail: {
          lead: "Off track · Plan revision 3 · The correction is ready to review.",
          excerpt: "Next: line up the Help center copy. Update due Dec 1.",
        },
      },
    ),
  ],
  things: [
    {
      id: "r-faq",
      aliases: ["r-emails"],
      kind: "made",
      title: "Crew FAQ and emails",
      line: "Version 2 · To review",
      who: "Harbor",
      date: "Nov 23",
      check: "limits",
      key: "T-19",
      state: "review",
      revision: 2,
      files: [
        { name: "crew-faq.md", kind: "Document", preview: faq },
        { name: "launch-email.md", kind: "Email", preview: launchEmail },
        { name: "fleet-email.md", kind: "Email", preview: fleetEmail },
      ],
      links: [
        "f-limits",
        "s-publish",
        "t-43",
        "d-together",
        "t-22",
        "f-assets",
      ],
    },
  ],
};

const printWaits: Thing = {
  id: "t-print",
  kind: "waiting",
  title: "Launch card print",
  line: "Waiting on you",
  who: "Tide",
  date: "2 h",
  key: "T-24",
  revision: 1,
  check: "assets",
  amount: "$1,240",
  links: ["f-assets"],
};
const scheduleWaits: Thing = {
  id: "t-22",
  kind: "waiting",
  title: "Launch email schedule",
  line: "Waiting on you",
  who: "Harbor",
  date: "14 h",
  key: "T-22",
  revision: 1,
  check: "assets",
  days: ["Dec 10", "Dec 12"],
  links: ["r-faq", "d-together"],
};
const helpPage: Thing = {
  id: "t-43",
  kind: "working",
  title: "Help center page",
  line: "Writing how to change plans",
  who: "Harbor",
  date: "4 min",
  key: "T-43",
  revision: 1,
  steps: [4, 7],
  check: "limits",
  links: ["r-faq"],
};

const live: Chapter = {
  id: "ch4",
  name: "Checking launch copy against the plan sheet",
  dates: "Since Nov 24",
  live: true,
  tasksDone: 0,
  notes: 1,
  things: [printWaits, scheduleWaits, helpPage],
  tasksOpen: 3,
  events: [
    event(
      "round",
      "RND-9",
      1,
      "Checking launch copy against the plan sheet",
      "Writing how to change plans. The print order and launch schedule wait on Elena Ortiz.",
      "Nov 25",
      "Harbor",
      ["t-43", "t-print", "t-22"],
      {
        detail: {
          lead: "Writing how to change plans.",
          excerpt: "The print order and launch schedule wait on Elena Ortiz.",
        },
      },
    ),
  ],
};

const steps: readonly Step[] = [
  {
    id: "s-publish",
    title: "Publish the FAQ",
    line: "To the help center’s Plans section",
    check: "limits",
    key: "T-45",
    revision: 3,
    blockedBy: ["T-19"],
    links: ["r-faq"],
  },
  {
    id: "s-recheck",
    title: "Check plan limits again",
    line: "Priya Nair checks",
    check: "limits",
    key: "T-46",
    revision: 3,
    verifies: "C-1",
    links: ["f-limits"],
  },
  {
    id: "s-read",
    title: "Read it as a buyer",
    line: "You decide",
    check: "clear",
    needs: "Elena Ortiz",
    key: "T-48",
    revision: 2,
    links: ["d-plain"],
  },
  {
    id: "s-pdf",
    title: "Make the preview as a PDF",
    line: "Harbor proposes",
    proposed: true,
    key: "KP-6",
    revision: 1,
    repairOf: "Crew launch preview",
    repairDescription: "Replaces Crew launch preview with a PDF preview.",
    decider: "Elena Ortiz",
    links: ["t-29"],
  },
];

function requestById(id: string): Request {
  const found: Request | undefined = requests.find((each) => each.id === id);
  if (!found) throw new Error(`No sample request ${id}`);
  return found;
}
const rawPayment = requestById("R-33");
const paymentTerm = (name: string) =>
  rawPayment.approval?.values.find((row) => row.name === name)?.value;
const payment: Request = {
  ...rawPayment,
  amount: rawPayment.amount ?? paymentTerm("Amount"),
  payee: rawPayment.payee ?? paymentTerm("Payee"),
  approvalPeriod: rawPayment.approvalPeriod ?? paymentTerm("Period"),
  effect: "Approving lets Tide send the print order to Tidewater Print.",
};
const resultSource = requestById("R-35");
const result: Request = {
  ...resultSource,
  question:
    "Check answers 4 and 9 against the plan sheet before support uses them.",
  target: { ...resultSource.target, title: "Crew FAQ and emails" },
  result: {
    ...fixture(resultSource.result),
    name: "Crew FAQ and emails",
    preview: faq,
  },
};
const question: Request = {
  ...requestById("R-32"),
  submittedVersion: 1,
};

const payAsk: Ask = {
  goalId: "gid-crew-launch",
  id: "payment",
  barTitle: `Pay ${payment.payee ?? "the vendor"}?`,
  who: payment.asker,
  verb: "asks to pay",
  age: payment.age,
  short: `Pay ${fixture(payment.payee)} ${fixture(payment.amount)}?`,
  title: payment.question,
  line: "The print order waits on you.",
  figure: { value: fixture(payment.amount), label: fixture(payment.payee) },
  act: "Review",
  about: ["t-print"],
  request: payment,
  waitsOn: "Elena Ortiz",
  waitsOnId: "elena",
  why: "The printer needs approval before Tide sends the launch card order.",
};
const resultAsk: Ask = {
  goalId: "gid-crew-launch",
  id: "result",
  who: result.asker,
  age: result.age,
  short: "Check answers 4 and 9",
  title: result.question,
  line: fixture(result.meanwhile),
  act: "Review",
  about: ["r-faq"],
  request: result,
  waitsOn: "Elena Ortiz",
  waitsOnId: "elena",
  why: "Support will use version 2 to answer questions about plan limits.",
};
const questionAsk: Ask = {
  goalId: "gid-crew-launch",
  id: "question",
  who: question.asker,
  verb: "asks",
  age: question.age,
  short: `${question.asker} needs a send date`,
  title: question.question,
  line: fixture(question.meanwhile).replace(/\.$/u, " until you answer."),
  act: "Answer",
  about: ["t-22"],
  request: question,
  waitsOn: "Elena Ortiz",
  waitsOnId: "elena",
  why: "The launch email needs a send date before Harbor can schedule it.",
  fallback:
    "If I don’t hear by Nov 28, I’ll ask again before scheduling anything.",
};

const confirmationEffects = [
  "Takes Harbor off Crew launch",
  "Cancels 2 planned tasks",
  "Tells the Help center page’s agent at its next call",
];
const confirmation: NonNullable<Scene["confirmation"]> = {
  href: routePath("goal_link", { token: "3vb8yt6c" }),
  checks: [
    {
      key: "C-1",
      text: fixture(checks[0]).name,
      by: "Priya Nair",
      when: "Nov 24",
      proof: "Crew plan sheet · Priya Nair",
      href: planSheetHref,
    },
    {
      key: "C-2",
      text: fixture(checks[1]).name,
      by: "Priya Nair",
      when: "Nov 25",
      proof: "Launch asset checklist · Priya Nair",
      href: resultHref,
      claim: "Harbor also says it passes",
      needsOwnerPass: false,
    },
    {
      key: "C-3",
      text: fixture(checks[2]).name,
      by: "Elena Ortiz",
      when: "Nov 24",
      proof: "Buyer read-through · Elena Ortiz",
      href: `${routePath("goal_live", { namespace: world.org.slug, space: "crew", key: "G-1" })}?at=4#f-clear`,
    },
  ],
  effects: confirmationEffects,
  effect: confirmationEffects.join(" · "),
  spend: "$16.40",
  revision: 1,
};
const confirmAsk: Ask = {
  goalId: "gid-crew-launch",
  id: "confirm",
  who: "Harbor",
  verb: "reports done",
  age: "20 min",
  short: "All 3 checks pass",
  title: "Crew launch: All 3 checks pass · confirm it’s achieved",
  line: "Confirming closes the goal.",
  figure: { value: "3 of 3", label: "checks pass" },
  act: "Review",
  about: [],
  waitsOn: "Elena Ortiz",
  waitsOnId: "elena",
  request: {
    id: "R-41",
    recordId: "request-demo-crew-achievement",
    kind: "Goal decision",
    asker: "Harbor",
    askerId: "harbor",
    age: "20 min",
    minutes: 20,
    target: { ...payment.target, title: "Crew launch" },
    question: "Crew launch: All 3 checks pass · confirm it’s achieved",
    goalAction: "confirm",
    achievement: confirmation,
    goalFact: { owner: "Elena Ortiz", passed: 3, total: 3, due: "Dec 10" },
  },
};

const planTasks: readonly PlanTask[] = [
  {
    id: "t-checklist",
    key: "T-17",
    title: "Launch checklist",
    state: "done",
    who: "Harbor",
    line: "Used by Harbor",
  },
  {
    id: "r-sheet",
    key: "T-18",
    title: "Crew plan sheet",
    state: "done",
    who: "Harbor",
    line: "Accepted · Used by Harbor",
  },
  {
    id: "r-faq",
    key: "T-19",
    title: "Crew FAQ and emails",
    state: "live",
    who: "Harbor",
    line: "Version 2 · To review",
  },
  {
    id: printWaits.id,
    key: "T-24",
    title: printWaits.title,
    state: "live",
    who: printWaits.who,
    line: printWaits.line,
  },
  {
    id: scheduleWaits.id,
    key: scheduleWaits.key,
    title: scheduleWaits.title,
    state: "live",
    who: scheduleWaits.who,
    line: scheduleWaits.line,
  },
  {
    id: helpPage.id,
    key: helpPage.key,
    title: helpPage.title,
    state: "live",
    who: helpPage.who,
    line: helpPage.line,
  },
  {
    id: "t-29",
    key: "T-29",
    title: "Crew launch preview",
    state: "failed",
    who: "Harbor",
    line: "Can’t open crew-launch-preview.key",
  },
  ...steps
    .filter((step) => !step.proposed)
    .map((step): PlanTask => ({
      id: step.id,
      key: step.key,
      title: step.title,
      state: "planned",
      who: "Harbor",
      line: step.line,
    })),
];

const base: Scene = {
  decisionScope: {
    organizationId: world.org.id,
    spaceId: "space-demo-1",
    goalId: "gid-crew-launch",
  },
  id: "waiting",
  goal: goalSample("default").title,
  key: "G-1",
  goalHref,
  spaceHref: routePath("space", { namespace: "rowanfield", space: "crew" }),
  liveHref: goalHref + "/live",
  stopHref: goalHref + "?ask-sponsor-to-stop",
  startLabel: "Started Nov 3",
  tone: "off",
  status: "Off track",
  why: "A check failed Nov 20",
  agent: "Harbor",
  agentId: "harbor",
  agents: agents.filter(({ name }) => name === "Harbor" || name === "Tide"),
  sponsor: "Miles Carter",
  reader: "Elena Ortiz",
  readerId: "elena",
  owner: "Elena Ortiz",
  role: "owner",
  readerPresence: "Here now",
  since: "Nov 3",
  due: "Dec 10",
  round: {
    number: 9,
    cap: 20,
    age: "4 min ago",
    nextUpdate: "Dec 1",
    headline: live.name,
    sponsor: "Miles Carter",
  },
  plan: {
    number: 3,
    reason: "Correct the published limits before the launch email goes out.",
    difference: "Plan changed: +2 · 1 moved",
    done: 2,
    total: 10,
    discovered: 2,
    previous: 2,
  },
  planTasks,
  checks,
  chapters: [checklist, disagree, correcting, live],
  steps,
  more: 0,
  milestones: [],
  asks: [payAsk, resultAsk, questionAsk],
  tasks: 10,
  termsVersion: 1,
};

const paid: AttributedThing = {
  id: "d-paid",
  kind: "decided",
  title: "Pay Tidewater Print $1,240",
  line: "You approved",
  who: "Elena Ortiz",
  authorId: "elena",
  date: "Nov 25",
  key: "D-5",
  revision: 1,
  check: "assets",
  links: ["t-print"],
};
const dated: AttributedThing = {
  id: "d-send",
  kind: "decided",
  title: "Launch email send date",
  line: "You decided",
  who: "Elena Ortiz",
  authorId: "elena",
  date: "Nov 25",
  key: "D-6",
  revision: 1,
  check: "assets",
  links: ["t-22"],
};

const things = (
  scene: GoalScene,
  change: (thing: ScopedThing) => ScopedThing | undefined,
  add?: AttributedThing,
): GoalScene => ({
  ...scene,
  chapters: scene.chapters.map((chapter) => ({
    ...chapter,
    things: [
      ...chapter.things.flatMap((thing) =>
        thing.id === add?.id ? [] : (change(thing) ?? []),
      ),
      ...(add && chapter.live ? [{ ...add, spaceId: scene.spaceId }] : []),
    ],
  })),
});

export function settle(
  scene: GoalScene,
  {
    ask,
    verb,
    answer,
    picked,
    reason,
    details,
    passes,
    actor,
    actorId = actor === undefined ? scene.readerId : undefined,
    pendingRace = false,
  }: Decision & {
    actor?: string;
    actorId?: string;
    pendingRace?: boolean;
    passes?: readonly string[];
  },
): GoalScene {
  const author = actor ?? scene.reader;
  if (
    ask === "confirm" &&
    (!scene.confirmation || author !== (scene.owner ?? scene.reader))
  )
    return scene;
  const answered = scene.asks.find(({ id }) => id === ask);
  if (ask !== "confirm" && !answered) return scene;
  const next = { ...scene, asks: scene.asks.filter(({ id }) => id !== ask) };
  const subject = actorId === scene.readerId ? "You" : author;
  if (ask === "confirm") {
    const confirmation = scene.confirmation;
    const claimed =
      confirmation?.checks.filter(
        ({ claim, needsOwnerPass }) => needsOwnerPass ?? Boolean(claim),
      ) ?? [];
    if (verb === "Confirmed") {
      if (
        confirmation?.revision === undefined ||
        details?.version !== confirmation.revision ||
        claimed.length !== (passes?.length ?? 0) ||
        !claimed.every(({ key }) => passes?.includes(key))
      )
        return scene;
      return {
        ...(scene.spaceId === "crew" && scene.key === "G-1"
          ? {
              ...scopeScene(claimed.length ? claimedFinished : finished),
              reader: scene.reader,
              readerId: scene.readerId,
              owner: scene.owner,
            }
          : {
              ...next,
              ended: "Achieved Nov 25",
              status: "Achieved",
              confirmation: undefined,
            }),
        endState: "achieved",
      };
    }
    return {
      ...next,
      why: `${scene.owner ?? scene.reader} said not yet: “${reason ?? answer}” · Nov 25`,
      confirmation: undefined,
    };
  }
  if (ask === "payment") {
    const approved = verb === "Approved";
    const line = approved ? "Sending the print order" : "Approval declined";
    return things(
      {
        ...next,
        planTasks: next.planTasks?.map((task) =>
          task.id === "t-print"
            ? { ...task, line, state: approved ? "live" : "canceled" }
            : task,
        ),
      },
      (thing) =>
        thing.id !== "t-print"
          ? thing
          : approved
            ? {
                ...thing,
                kind: "working",
                line,
                date: "1 min",
              }
            : undefined,
      {
        ...paid,
        title: answered?.figure
          ? `Pay ${answered.figure.label} ${answered.figure.value}`
          : paid.title,
        line: approved ? `${subject} approved` : `${subject} declined`,
        who: author,
        authorId: actorId,
        quote: reason,
      },
    );
  }
  if (ask === "result") {
    const line =
      verb === "Accepted"
        ? "Version 2 · Accepted"
        : verb === "Declined"
          ? `Version 2 · ${subject} declined it`
          : `Version 2 · ${subject} requested changes`;
    return things(
      {
        ...next,
        planTasks: next.planTasks?.map((task) =>
          task.id === "r-faq" ? { ...task, line } : task,
        ),
      },
      (thing) =>
        thing.id === "r-faq"
          ? {
              ...thing,
              line,
              state: verb === "Accepted" ? "shipped" : "review",
            }
          : thing,
      withCatchUpOutcome(
        {
          id: "d-review",
          kind: "decided",
          title: "Review of Crew FAQ and emails",
          line,
          quote: reason,
          who: author,
          authorId: actorId,
          date: "Nov 25",
          key: "D-7",
          revision: 1,
          links: ["r-faq"],
        },
        verb === "Changes requested" ? "result-returned" : "result-reviewed",
      ),
    );
  }
  if (ask !== "question") {
    return answered
      ? things(
          ask === "blocked"
            ? { ...next, status: base.status, why: base.why }
            : next,
          (thing) =>
            ask === "blocked" && thing.id === blockedRecordId
              ? undefined
              : thing,
          {
            id: goalDecisionRecordId(ask),
            kind: "decided",
            title: answered.title,
            line: `${author} answered on the web`,
            quote: answer,
            who: author,
            authorId: actorId,
            date: "Nov 25",
            key: answered.request.id,
            revision: 1,
          },
        )
      : next;
  }
  return things(
    {
      ...next,
      planTasks: next.planTasks?.map((task) =>
        task.id === "t-22"
          ? { ...task, line: "Working on the email schedule" }
          : task,
      ),
    },
    (thing) =>
      thing.id === "t-22"
        ? {
            ...thing,
            kind: pendingRace ? "waiting" : "working",
            line: "Working on the email schedule",
            date: "1 min",
            days: picked ? [answer] : undefined,
          }
        : thing,
    withCatchUpOutcome(
      {
        ...dated,
        line: `${subject} decided`,
        who: author,
        authorId: actorId,
        quote: answer,
        ...(picked ? { title: `Send the launch email on ${answer}` } : {}),
      },
      "question-answered",
    ),
  );
}

const quiet: Scene = {
  ...(
    [
      { ask: "payment", verb: "Approved", answer: "$1,240" },
      { ask: "result", verb: "Accepted", answer: "" },
      { ask: "question", verb: "Answered", answer: "Dec 12", picked: true },
    ] as const
  ).reduce<GoalScene>(settle, scopeScene(base)),
  id: "quiet",
};

const extra = (chapter: Chapter, tasksDone: number): Chapter => ({
  ...chapter,
  tasksDone,
});

const script: Thing = {
  id: "t-script",
  kind: "working",
  title: "Buyers’ script",
  line: "Writing question 5 of 8",
  who: "Harbor",
  date: "9 min",
  check: "clear",
  key: "T-52",
};
const helpMap: Thing = {
  id: "t-map",
  kind: "working",
  title: "Help center map",
  line: "Placing 14 articles",
  who: "Harbor",
  date: "6 min",
  check: "limits",
  key: "T-53",
};
const reminder: Thing = {
  id: "t-remind",
  kind: "working",
  title: "Reminder email",
  line: "Drafting the subject line",
  who: "Harbor",
  date: "2 min",
  check: "assets",
  key: "T-54",
};
const guests: Thing = {
  id: "t-guests",
  kind: "working",
  title: "Buyer guest list",
  line: "Added 11 of 20",
  who: "Harbor",
  date: "18 min",
  check: "clear",
  key: "T-55",
};

const namedTasks: Readonly<Record<string, readonly string[]>> = {
  "m-help": ["r-sheet", "r-faq", "t-43", "t-map", "s-publish", "s-recheck"],
  "m-send": ["t-print", "t-22", "t-remind"],
  "m-buyers": ["t-checklist", "t-script", "t-guests", "s-read"],
};

function milestoneTasks(scene: Scene): readonly PlanTask[] {
  const current = scene.chapters.at(-1)?.things ?? [];
  const records = [
    ...planTasks,
    ...current.flatMap((thing): PlanTask[] =>
      planTasks.some(({ id }) => id === thing.id)
        ? []
        : [
            {
              id: thing.id,
              title: thing.title,
              state: "live",
              key: thing.key,
              revision: thing.revision,
              who: thing.who,
              line: thing.line,
            },
          ],
    ),
  ];
  const work = [
    "Review the handoff",
    "Verify the launch copy",
    "Read the buyer notes",
    "Check the publication links",
  ];
  const regions = ["US", "Canada", "UK", "EU", "Australia"];
  let nextTaskKey = 200;
  return scene.milestones.flatMap((milestone) => {
    const assigned = records.filter(({ id }) =>
      namedTasks[milestone.id]?.includes(id),
    );
    if (milestone.failed)
      assigned.push(fixture(planTasks.find(({ id }) => id === "t-29")));
    const counts = {
      done: milestone.done,
      live: milestone.live,
      planned: milestone.planned,
      failed: milestone.failed ?? 0,
    };
    return (Object.entries(counts) as [PlanTask["state"], number][]).flatMap(
      ([state, total]) => {
        const matches = assigned.filter((task) => task.state === state);
        return Array.from({ length: total }, (_, index): PlanTask => {
          const named = matches[index];
          if (named)
            return {
              ...named,
              revision: named.revision ?? 1,
              milestone: milestone.id,
            };
          const title = `${String(work[index % work.length])} · ${String(regions[Math.floor(index / work.length) % regions.length])} · Batch ${String(Math.floor(index / (work.length * regions.length)) + 1)}`;
          return {
            id: `${milestone.id}-${state}-${String(index + 1)}`,
            title,
            state,
            key: `T-${String(nextTaskKey++)}`,
            revision: 1,
            milestone: milestone.id,
            who: "Harbor",
          };
        });
      },
    );
  });
}

const fifty: Scene = {
  ...base,
  id: "fifty",
  tasks: 50,
  more: 15,
  plan: { ...fixture(base.plan), done: 26, total: 50, discovered: 42 },
  chapters: [
    extra(checklist, 5),
    extra(disagree, 8),
    extra(correcting, 11),
    {
      ...live,
      tasksDone: 2,
      tasksOpen: 5,
      things: [printWaits, scheduleWaits, helpPage, script],
    },
  ],
  milestones: [
    {
      id: "m-help",
      name: "Help center",
      check: "limits",
      done: 9,
      live: 2,
      planned: 9,
    },
    {
      id: "m-send",
      name: "Launch sends",
      check: "assets",
      done: 12,
      live: 2,
      planned: 6,
    },
    {
      id: "m-buyers",
      name: "Buyers’ read-through",
      check: "clear",
      done: 5,
      live: 1,
      planned: 3,
      failed: 1,
    },
  ],
};

const twoHundred: Scene = {
  ...base,
  id: "two-hundred",
  tasks: 200,
  more: 80,
  plan: { ...fixture(base.plan), done: 108, total: 200, discovered: 192 },
  chapters: [
    extra(checklist, 22),
    extra(disagree, 38),
    extra(correcting, 41),
    {
      ...live,
      tasksDone: 7,
      tasksOpen: 8,
      things: [
        printWaits,
        scheduleWaits,
        helpPage,
        script,
        helpMap,
        reminder,
        guests,
      ],
    },
  ],
  milestones: [
    {
      id: "m-help",
      name: "Help center",
      check: "limits",
      done: 31,
      live: 3,
      planned: 23,
    },
    {
      id: "m-send",
      name: "Launch sends",
      check: "assets",
      done: 44,
      live: 3,
      planned: 19,
      failed: 1,
    },
    {
      id: "m-kits",
      name: "Partner kits",
      check: "assets",
      done: 18,
      live: 0,
      planned: 25,
    },
    {
      id: "m-buyers",
      name: "Buyers’ read-through",
      check: "clear",
      done: 15,
      live: 2,
      planned: 16,
    },
  ],
};

const passed: readonly Check[] = confirmation.checks.map((finding, index) => ({
  ...fixture(checks[index]),
  state: "passed",
  words: `Passed · ${finding.by === "Elena Ortiz" ? "You" : finding.by}, ${finding.when.replace(" ", "\u00a0")}`,
  evidence: {
    name: fixture(finding.proof.split(" · ")[0]),
    source: finding.by,
    href: fixture(finding.href),
  },
}));

const ready: SampleChapter = {
  ...live,
  name: "Waiting for launch confirmation",
  tasksOpen: 3,
  spend: "$16.40 as of Nov 25, 11:20 AM",
  events: [
    event(
      "check",
      "C-1",
      2,
      "Plan limits now pass",
      "Priya Nair matched the published limits against the Crew plan sheet.",
      "Nov 24",
      "Priya Nair",
      ["r-sheet", "f-limits2"],
      { authorId: "priya" },
    ),
    event(
      "check",
      "C-3",
      1,
      "Buyer read-through passed",
      "Elena Ortiz checked that a buyer can understand the limits and phone support.",
      "Nov 24",
      "Elena Ortiz",
      ["f-clear"],
      { authorId: "elena" },
    ),
    event(
      "check",
      "C-2",
      2,
      "Eight launch assets checked",
      "The asset checklist covers all eight files and pages.",
      "Nov 25",
      "Priya Nair",
      ["r-faq", "f-assets2"],
      { authorId: "priya" },
    ),
    event(
      "round",
      "RND-10",
      1,
      "Waiting for launch confirmation",
      "The corrected copy and the buyer read-through are ready.",
      "Nov 25",
      "Harbor",
      undefined,
      {
        detail: {
          lead: "The corrected copy and the buyer read-through are ready.",
          excerpt: "",
        },
      },
    ),
    event(
      "update",
      "U-4",
      1,
      "Harbor reports done",
      "On track · Plan revision 3 · All three checks pass independently. Next: Elena confirms whether the goal is achieved.",
      "Nov 25",
      "Harbor",
      ["f-limits2", "f-assets2", "f-clear"],
      { health: "onTrack" },
    ),
  ],
  things: [
    {
      id: "f-limits2",
      kind: "checked",
      title: "Plan limits match the shipped plan sheet",
      line: "Passed · Priya Nair",
      who: "Priya Nair",
      authorId: "priya",
      date: "Nov 24",
      check: "limits",
      key: "C-1",
      revision: 2,
      state: "passed",
      evidence: "Crew plan sheet · Priya Nair",
      links: ["r-faq"],
    },
    {
      id: "f-clear",
      kind: "checked",
      title: "Clear for non-technical buyers",
      line: "Passed · You",
      who: "Elena Ortiz",
      authorId: "elena",
      date: "Nov 24",
      check: "clear",
      key: "C-3",
      revision: 1,
      state: "passed",
      evidence: "Buyer read-through · Elena Ortiz",
      links: ["d-plain"],
    },
    {
      id: "f-assets2",
      kind: "checked",
      title: "Eight launch assets checked",
      line: "Passed · Priya Nair",
      who: "Priya Nair",
      authorId: "priya",
      date: "Nov 25",
      check: "assets",
      key: "C-2",
      revision: 2,
      state: "passed",
      evidence: "Launch asset checklist · Priya Nair",
      links: ["r-faq"],
    },
    paid,
    helpPage,
  ],
  tasksDone: 4,
};

const accepted: Chapter = {
  ...correcting,
  things: correcting.things.map((thing) => ({
    ...thing,
    line: "Version 2 · Accepted",
    state: "shipped",
    usedBy: "Harbor",
  })),
};

const done: Scene = {
  ...base,
  id: "done",
  tone: "ok",
  status: "Ready",
  why: "All 3 checks pass · confirm it’s achieved",
  checks: passed,
  chapters: [checklist, disagree, accepted, ready],
  steps: [],
  asks: [confirmAsk],
  reported: "Harbor reports done · 3 of 3 checked",
  confirmation,
  round: {
    ...fixture(base.round),
    number: 10,
    age: "20 min ago",
    headline: ready.name,
  },
  plan: { ...fixture(base.plan), done: 6 },
  planTasks: planTasks.map((task) =>
    ["r-faq", "t-print", "t-22", "s-read"].includes(task.id)
      ? {
          ...task,
          state: "done",
          line:
            task.id === "r-faq"
              ? "Version 2 · Accepted · Used by Harbor"
              : "Done",
        }
      : task,
  ),
};

const claimedConfirmation: NonNullable<Scene["confirmation"]> = {
  ...confirmation,
  revision: 2,
  checks: confirmation.checks.map((finding) =>
    finding.key === "C-2"
      ? {
          ...finding,
          by: "Harbor",
          proof: "Launch asset checklist · Harbor",
          claim: "Harbor says it passes",
          needsOwnerPass: true,
        }
      : finding,
  ),
};
const claimedTitle = "Harbor says 1 check passes · review it to confirm";
const claimedDone: Scene = {
  ...done,
  id: "claimed-done",
  why: claimedTitle,
  reported: "Harbor reports done · 2 of 3 checked",
  checks: passed.map((check) =>
    check.id === "assets"
      ? {
          ...check,
          state: "says",
          words: "Harbor says it passes",
          evidence: {
            name: "Launch asset checklist",
            source: "Harbor",
            href: resultHref,
          },
        }
      : check,
  ),
  confirmation: claimedConfirmation,
  chapters: [
    checklist,
    disagree,
    accepted,
    {
      ...ready,
      events: ready.events?.map((entry) =>
        entry.key === "C-2"
          ? {
              ...entry,
              who: "Harbor",
              authorId: "harbor",
              name: "Harbor reports a pass",
              links: ["r-faq"],
            }
          : entry.key === "U-4"
            ? {
                ...entry,
                line: "On track · Plan revision 3 · Two checks pass independently. Harbor reports the third against its asset checklist.",
              }
            : entry,
      ),
      things: ready.things.map((thing) =>
        thing.check === "assets" && thing.kind === "checked"
          ? {
              ...thing,
              state: "says",
              who: "Harbor",
              authorId: "harbor",
              line: "Harbor says it passes",
              evidence: "Launch asset checklist · Harbor",
            }
          : thing,
      ),
    },
  ],
  asks: [
    {
      ...confirmAsk,
      short: "Harbor says 1 check passes",
      title: `Crew launch: ${claimedTitle}`,
      figure: { value: "2 of 3", label: "independently checked" },
      request: {
        ...confirmAsk.request,
        question: `Crew launch: ${claimedTitle}`,
        achievement: claimedConfirmation,
        goalFact: { ...fixture(confirmAsk.request.goalFact), passed: 2 },
      },
    },
  ],
};

const finished: Scene = {
  ...done,
  id: "finished",
  tone: "done",
  status: "Achieved",
  why: "You confirmed Nov 25",
  chapters: [
    checklist,
    disagree,
    accepted,
    {
      ...ready,
      live: false,
      dates: "Nov 24–25",
      name: "Launch materials are ready for confirmation",
      by: "Harbor",
      ended: "Achieved Nov 25 · confirmed by Elena Ortiz",
      tasksOpen: 0,
      events: [
        ...(ready.events ?? []),
        event(
          "stop",
          "G-1",
          1,
          "Achieved Nov 25 · confirmed by Elena Ortiz",
          confirmation.effect,
          "Nov 25",
          "Elena Ortiz",
          undefined,
          { authorId: "elena" },
        ),
      ],
    },
  ],
  asks: [],
  reported: undefined,
  ended: "Achieved Nov 25",
  confirmation: undefined,
  pursuit: "released",
  round: undefined,
};

const checkedByOwner: AttributedThing = {
  id: "f-assets2",
  kind: "checked",
  title: fixture(checks[1]).name,
  line: "Passed · You",
  who: "Elena Ortiz",
  authorId: "elena",
  date: "Nov 25",
  check: "assets",
  key: "C-2",
  revision: 3,
  state: "passed",
  evidence: "Launch asset checklist · Harbor",
  links: ["r-faq"],
};
const claimedFinished: Scene = {
  ...finished,
  checks: finished.checks.map((check) =>
    check.id === "assets"
      ? {
          ...check,
          words: "Passed · You, Nov\u00a025",
          decidedBy: "Elena Ortiz",
          evidence: {
            name: "Launch asset checklist",
            source: "Harbor",
            href: resultHref,
          },
        }
      : check,
  ),
  chapters: [
    checklist,
    disagree,
    accepted,
    {
      ...fixture(finished.chapters[3]),
      things: fixture(claimedDone.chapters[3]).things.map((thing) =>
        thing.id === "f-assets2" ? checkedByOwner : thing,
      ),
      events: [
        ...(fixture(claimedDone.chapters[3]).events ?? []),
        event(
          "check",
          "C-2",
          3,
          "Elena Ortiz passed the asset check",
          "Reviewed Harbor’s linked asset checklist and passed the claimed check.",
          "Nov 25",
          "Elena Ortiz",
          ["f-assets2"],
          { authorId: "elena" },
        ),
        event(
          "stop",
          "G-1",
          1,
          "Achieved Nov 25 · confirmed by Elena Ortiz",
          confirmation.effect,
          "Nov 25",
          "Elena Ortiz",
          undefined,
          { authorId: "elena" },
        ),
      ],
    },
  ],
};

const first: Scene = {
  ...base,
  id: "first",
  tone: "new",
  status: "New",
  why: "No update yet",
  round: undefined,
  since: "Nov 25",
  checks: checks.map((check) => ({
    ...check,
    state: "unchecked" as const,
    words: check.id === "clear" ? "Not checked · You decide" : "Not checked",
    viewerDecides: check.id === "clear",
    evidence: undefined,
    claimedBy: undefined,
  })),
  chapters: [
    {
      id: "ch1",
      name: "Scoping the launch",
      dates: "Since Nov 25",
      live: true,
      tasksDone: 0,
      tasksOpen: 1,
      notes: 0,
      things: [
        {
          id: "t-read",
          kind: "working",
          title: "Launch checklist",
          line: "Reading the plan sheet",
          who: "Harbor",
          date: "3 min",
          key: "T-17",
          revision: 1,
          check: "assets",
          files: [{ name: "crew-plan-sheet.csv", preview: sheet }],
        },
      ],
    },
  ],
  steps: [
    {
      id: "s-limits",
      title: "Settle the plan limits",
      line: "Will need Priya Nair",
      check: "limits",
      needs: "Priya Nair",
    },
    {
      id: "s-emails",
      title: "Draft the launch emails",
      line: "Crew and Fleet",
      check: "assets",
    },
    {
      id: "s-read",
      title: "Read it as a buyer",
      line: "You decide",
      check: "clear",
      needs: "Elena Ortiz",
    },
  ],
  asks: [],
  tasks: 4,
  plan: {
    number: 1,
    reason: "Set the launch limits, draft the emails and read them as a buyer.",
    difference: "+4 · 0 moved · 0 dropped",
    done: 0,
    total: 4,
    discovered: 0,
  },
  planTasks: [
    {
      id: "t-read",
      key: "T-17",
      title: "Launch checklist",
      state: "live",
      who: "Harbor",
      line: "Reading the plan sheet",
    },
    {
      id: "s-limits",
      key: "T-18",
      title: "Settle the plan limits",
      state: "planned",
      who: "Harbor",
      line: "Will need Priya Nair",
    },
    {
      id: "s-emails",
      key: "T-19",
      title: "Draft the launch emails",
      state: "planned",
      who: "Harbor",
      line: "Crew and Fleet",
    },
    {
      id: "s-read",
      key: "T-48",
      title: "Read it as a buyer",
      state: "planned",
      who: "Harbor",
      line: "You decide",
    },
  ],
};

function worst(): Scene {
  const long =
    "Подтверждение лимитов тарифа и телефонной поддержки для всех региональных команд";
  const names = [
    "Reconciled every partner’s user limit with the plan sheet and the billing export",
    "プラン表とヘルプセンターの記載をそろえた",
    "Überarbeitung der Einführungs-E-Mails für Bestandskundinnen und Bestandskunden",
    "Asked",
    "قارنّا حدود الخطة مع ورقة الأسعار",
  ];
  const months = [
    "Feb",
    "Mar",
    "Apr",
    "May",
    "Jun",
    "Jul",
    "Aug",
    "Sep",
    "Oct",
    "Nov",
  ];
  const many: Check[] = Array.from({ length: 12 }, (_, index) => ({
    id: index < 3 ? fixture(checks[index]).id : `w${String(index)}`,
    key: `C-${String(index + 1)}`,
    name:
      index === 4
        ? long
        : index === 5
          ? "プランの上限が公開中のプラン表と一致している"
          : fixture(checks[index % 3]).name,
    state: fixture(
      (["failed", "says", "unchecked", "passed"] as const)[index % 4],
    ),
    words: fixture(
      [
        "Failed · Maximiliane Konstantinopolitanski-Featherstonehaugh, Nov\u00a020",
        "Harbor says it passes",
        "Not checked · You decide",
        "Passed · 佐藤 美咲, Nov\u00a018",
      ][index % 4],
    ),
    viewerDecides: index % 4 === 2,
  }));
  const records = [...disagree.things, ...correcting.things];
  const past: Chapter[] = Array.from({ length: 39 }, (_, index) => ({
    id: `w${String(index + 1)}`,
    name: fixture(names[index % names.length]),
    dates: `${fixture(months[Math.floor(index / 4)])} ${String(1 + (index % 4) * 7)}–${String(7 + (index % 4) * 7)}`,
    by: "Harbor",
    tasksDone: index <= 23 ? 3 : 2,
    notes: 14 + index,
    plan: index % 6 === 0 ? "Plan changed: +12 · 4 moved" : undefined,
    things:
      index === 38
        ? records
        : index > 35
          ? [
              ...records.map((thing) => ({
                ...thing,
                id: `${thing.id}-${String(index)}`,
                title: index === 37 ? long : thing.title,
                aliases: undefined,
                links: thing.links
                  ?.filter((link) => records.some(({ id }) => id === link))
                  .map((link) => `${link}-${String(index)}`),
              })),
            ]
          : [
              {
                id: `wd-${String(index)}`,
                kind: "decided" as const,
                title: fixture(names[(index + 2) % names.length]),
                line: "Maximiliane Konstantinopolitanski-Featherstonehaugh decided",
                who: "Maximiliane Konstantinopolitanski-Featherstonehaugh",
                date: "Mar 4",
                key: `D-${String(20 + index)}`,
                revision: 1,
                check: fixture(many[index % many.length]).id,
              },
            ],
  }));
  const payee = "Tidewater Print & Reprographics (Überregional) GmbH";
  const payTitle = `Pay ${payee} for October, all regions?`;
  const resultTitle = `${resultAsk.title} ${long}`;
  return {
    ...twoHundred,
    id: "worst",
    goal: "Crew launch for every region, reseller and partner programme in the 2027 plan year",
    checks: many,
    chapters: [
      ...past,
      {
        ...fixture(twoHundred.chapters.at(-1)),
        name: fixture(names[2]),
        tasksDone: 6,
        things: fixture(twoHundred.chapters.at(-1)).things.map(
          (thing, index) => ({
            ...thing,
            title: index === 0 ? long : thing.title,
            amount: thing.amount && "$1,240,000.00",
          }),
        ),
      },
    ],
    steps: steps.map((step, index) =>
      index === 1 ? { ...step, title: fixture(names[0]) } : step,
    ),
    asks: [
      {
        ...payAsk,
        barTitle: `Pay ${payee}?`,
        short: `Pay ${payee} $1,240,000.00?`,
        title: payTitle,
        figure: {
          value: "$1,240,000.00",
          label: payee,
        },
        request: {
          ...payment,
          question: payTitle,
          payee,
          amount: "$1,240,000.00",
        },
      },
      {
        ...resultAsk,
        title: resultTitle,
        request: { ...resultAsk.request, question: resultTitle },
      },
      questionAsk,
    ],
  };
}

const worstScene = worst();
const stress: Scene = {
  ...worstScene,
  planTasks: milestoneTasks(worstScene).map((task) => ({
    ...task,
    title:
      worstScene.chapters.at(-1)?.things.find(({ id }) => id === task.id)
        ?.title ??
      worstScene.steps.find(({ id }) => id === task.id)?.title ??
      task.title,
  })),
};
const beforePlan: Scene = {
  ...first,
  id: "before-plan",
  why: "Harbor hasn’t shared a plan yet",
  plan: undefined,
  planTasks: [],
  steps: [],
  tasks: 1,
};
const unassigned: Scene = {
  ...beforePlan,
  id: "unassigned",
  why: "No agent is working on this yet.",
  pursuit: "unassigned",
  pursuitPrompt: {
    href: routePath("goal_link", { token: "3vb8yt6c" }),
    connected: true,
  },
  agent: "",
  agentId: undefined,
  sponsor: "",
  agents: [],
  chapters: [],
  tasks: 0,
};
const waitingOther: Scene = {
  ...things(scopeScene(base), (thing) =>
    thing.kind === "waiting"
      ? {
          ...thing,
          line:
            thing.id === "t-print"
              ? "Waiting on Dana Brooks"
              : "Waiting on Priya Nair",
        }
      : thing,
  ),
  id: "waiting-other",
  asks: [],
  otherAsks: [
    {
      ...payAsk,
      waitsOn: "Dana Brooks",
      waitsOnId: "dana",
      line: "The print order waits on Dana Brooks.",
    },
    { ...resultAsk, waitsOn: "Priya Nair", waitsOnId: "priya" },
    { ...questionAsk, waitsOn: "Priya Nair", waitsOnId: "priya" },
  ],
  planTasks: base.planTasks?.map((task) =>
    task.id === "t-print"
      ? { ...task, line: "Waiting on Dana Brooks" }
      : task.id === "t-22"
        ? { ...task, line: "Waiting on Priya Nair" }
        : task,
  ),
};
const doneViewer: Scene = {
  ...done,
  id: "done-viewer",
  role: "member",
  reader: "Miles Carter",
  readerId: "miles",
  readerPresence: undefined,
  why: "All 3 checks pass · waiting for Elena Ortiz to confirm",
  asks: [],
  otherAsks: [{ ...confirmAsk, age: "20 min ago" }],
};
const dropped: Scene = {
  ...quiet,
  id: "dropped",
  status: "Dropped",
  why: "Elena Ortiz dropped it because the Crew launch moved to next quarter.",
  ended: "Dropped Nov 25",
  pursuit: "released",
  checks: frozenChecks(quiet.checks),
  round: undefined,
  steps: [],
  chapters: [
    checklist,
    disagree,
    correcting,
    {
      ...live,
      live: false,
      dates: "Nov 24–25",
      by: "Harbor",
      name: "The launch stops here",
      ended: "Dropped Nov 25 · Elena Ortiz",
      tasksOpen: 0,
      things: [],
      events: [
        ...(live.events ?? []),
        event(
          "stop",
          "G-1",
          1,
          "Elena Ortiz dropped Crew launch",
          "The Crew launch moved to next quarter. Harbor was released and planned tasks were canceled.",
          "Nov 25",
          "Elena Ortiz",
          undefined,
          { authorId: "elena" },
        ),
      ],
    },
  ],
};
const reopened: Scene = {
  ...finished,
  id: "reopened",
  tone: "new",
  status: "Active",
  why: unassigned.why,
  ended: undefined,
  due: "Dec 10",
  pursuit: "unassigned",
  pursuitPrompt: unassigned.pursuitPrompt,
  termsVersion: 2,
  agent: "",
  agentId: undefined,
  sponsor: "",
  agents: [],
  reopened: {
    date: "Nov 26",
    who: "Elena Ortiz",
    previousEnd: "Achieved Nov 25 · confirmed by Elena Ortiz",
  },
  checks: first.checks.map((check, index) => ({
    ...check,
    reset: `Passed ${fixture(confirmation.checks[index]).when} · before it was reopened`,
  })),
  chapters: [
    ...finished.chapters,
    {
      id: "ch5",
      name: "Crew launch reopened",
      dates: "Since Nov 26",
      live: true,
      notes: 0,
      tasksDone: 0,
      things: [],
      events: [
        event(
          "reopen",
          "G-1",
          2,
          "Elena Ortiz reopened Crew launch",
          "Terms version 2 · Cadence resumed. Checks are reset pending new findings.",
          "Nov 26",
          "Elena Ortiz",
          undefined,
          { authorId: "elena" },
        ),
      ],
    },
  ],
};
const paused: Scene = {
  ...base,
  id: "paused",
  pursuit: "paused",
};

const extraSteps: readonly Step[] = [
  {
    id: "s-partners",
    key: "T-49",
    revision: 4,
    title: "Check the partner launch kit",
    line: "Confirm links for resellers",
    check: "assets",
  },
  {
    id: "s-locales",
    key: "T-50",
    revision: 4,
    title: "Verify translated plan limits",
    line: "German and Japanese",
    check: "limits",
    verifies: "C-1",
  },
  {
    id: "s-hand-off",
    key: "T-51",
    revision: 4,
    title: "Hand over the buyer guide",
    line: "Support team copy",
    check: "clear",
  },
];
const revised: Scene = {
  ...base,
  id: "revised",
  steps: [
    fixture(steps[2]),
    fixture(steps[0]),
    fixture(extraSteps[0]),
    fixture(steps[3]),
  ],
  tasks: 11,
  plan: {
    ...fixture(base.plan),
    number: 4,
    previous: 3,
    reason:
      "Prioritize the buyer read-through and partner checks. The Help center page can finish on its own.",
    difference: "Plan changed: +1 · 1 moved · 2 dropped",
    canceled: [fixture(steps[1]).title],
    leftOut: [helpPage.title],
    total: 9,
    discovered: 2,
  },
  chapters: [
    checklist,
    disagree,
    correcting,
    {
      ...live,
      things: live.things.map((thing) =>
        thing.id === "t-43"
          ? {
              ...thing,
              outside: true,
              line: "Not in plan revision 4 · Writing how to change plans",
            }
          : thing,
      ),
      plan: "Plan changed: +1 · 1 moved · 2 dropped",
      events: [
        ...(live.events ?? []),
        event(
          "plan",
          "P-4",
          4,
          "Plan revision 4",
          "+1 · 1 moved · 2 dropped. Prioritize the buyer read-through; let the Help center page finish on its own.",
          "Nov 25",
          "Harbor",
          ["s-partners", "t-43"],
        ),
      ],
    },
  ],
  planTasks: [
    ...planTasks.map((task): PlanTask =>
      task.id === "s-recheck"
        ? { ...task, state: "canceled", line: "Dropped from Harbor’s plan" }
        : task.id === "t-43"
          ? {
              ...task,
              outside: true,
              line: "Not in plan revision 4 · Writing how to change plans",
            }
          : task,
    ),
    {
      id: "s-partners",
      key: "T-49",
      title: "Check the partner launch kit",
      state: "planned",
      who: "Harbor",
      line: "Confirm links for resellers",
    },
  ],
};
const outside: Scene = {
  ...base,
  id: "out-of-plan",
  tasks: 11,
  planTasks: [
    ...planTasks,
    {
      id: guests.id,
      title: guests.title,
      key: guests.key,
      state: "live",
      who: guests.who,
      line: guests.line,
      outside: true,
    },
  ],
  chapters: [
    checklist,
    disagree,
    correcting,
    {
      ...live,
      tasksOpen: 4,
      things: [...live.things, { ...guests, outside: true }],
    },
  ],
};
const blockedQuestion =
  "Can you provide the approved regional pricing sheet for Germany and Japan?";
const blockedRequest = {
  id: "R-42",
  recordId: "request-demo-regional-sheet",
  kind: "Goal decision",
  goalAction: "provide",
  asker: "Harbor",
  askerId: "harbor",
  assignedToId: "elena",
  age: "1 h",
  minutes: 60,
  target: payment.target,
  question: blockedQuestion,
  blocking: true,
  meanwhile: "Drafting buyer notes while I wait.",
} satisfies Request;
const blockedAsk: Ask = {
  ...questionAsk,
  id: "blocked",
  who: blockedRequest.asker,
  age: blockedRequest.age,
  about: [blockedRecordId],
  title: blockedQuestion,
  short: "Provide the regional pricing sheet",
  act: "Answer",
  line: blockedRequest.meanwhile,
  why: "I can’t verify the regional limits without the approved sheet.",
  chat: undefined,
  fallback: undefined,
  request: blockedRequest,
};
const blockedChapter: Chapter = {
  ...live,
  tasksOpen: 1,
  things: [
    {
      id: blockedRecordId,
      kind: "waiting",
      title: blockedAsk.short,
      line: "Waiting on you",
      who: blockedRequest.asker,
      date: blockedRequest.age,
      key: blockedRequest.id,
      revision: 1,
    },
    helpPage,
  ],
  events: [
    event(
      "round",
      "RND-9",
      1,
      live.name,
      blockedRequest.meanwhile,
      "Nov 25",
      "Harbor",
      [blockedRecordId, helpPage.id],
      { detail: { lead: blockedRequest.meanwhile, excerpt: "" } },
    ),
  ],
};
const nineAsks: readonly Ask[] = [
  payAsk,
  resultAsk,
  questionAsk,
  ...[
    {
      who: "Quill",
      askerId: "quill",
      topic: "Which partner guide should we update first?",
      short: "Choose the first partner guide",
      options: ["New partners", "Existing partners"],
    },
    {
      who: "Scout",
      askerId: "scout",
      topic: "Who should join the buyer read-through?",
      short: "Choose a read-through group",
      options: ["Recruit five Crew buyers", "Ask the support team"],
    },
    {
      who: "Tide",
      askerId: "tide",
      topic: "Where should the print proof be delivered?",
      short: "Choose where the print proof goes",
      options: ["Marketing", "Reception"],
    },
    {
      who: "Harbor",
      askerId: "harbor",
      topic: "Which reply address should we use for the Crew launch email?",
      short: "Choose a reply address",
      options: ["Support", "Product marketing"],
    },
    {
      who: "Scout",
      askerId: "scout",
      topic: "Which partner announcement should I translate next?",
      short: "Choose the next translation",
      options: ["German", "Japanese"],
    },
    {
      who: "Quill",
      askerId: "quill",
      topic: "Where should the launch checklist be filed?",
      short: "Choose where to file the checklist",
      options: ["Crew launch", "Partner operations"],
    },
  ].map(({ who, askerId, topic, short, options }, index): Ask => ({
    goalId: "gid-crew-launch",
    id: `demo-question-${String(index + 1)}`,
    who,
    age: `${String(index + 3)} h`,
    title: topic,
    short,
    act: "Answer",
    line: "Continuing the launch checks.",
    about: [],
    waitsOn: "Elena Ortiz",
    waitsOnId: "elena",
    request: {
      id: `R-${String(index + 43)}`,
      kind: "Question",
      asker: who,
      askerId,
      recordId: `request-demo-extra-${String(index + 1)}`,
      age: `${String(index + 3)} h`,
      minutes: (index + 3) * 60,
      question: topic,
      target: payment.target,
      meanwhile: "Continuing the launch checks.",
      options: options.map((label, option) => ({
        id: String(option + 1),
        label,
        recommended: option === 0,
      })),
    },
  })),
];

function unavailable(
  id: string,
  surface: Scene["surface"],
  availabilityDetails?: Scene["availabilityDetails"],
): Scene {
  return { ...base, id, surface, availabilityDetails, asks: [] };
}

function frozenChecks(current: readonly Check[]): readonly Check[] {
  return current.map((check) => ({
    ...check,
    words: check.words.replace(" · You decide", ""),
    decidedBy: undefined,
    viewerDecides: false,
  }));
}

const unavailableRecords = {
  "t-print": "approval",
  "t-22": "question",
  "r-faq": "review",
  "t-43": "work",
} as const;

function unavailableGoal(
  state: NonNullable<Scene["unavailableRequests"]>["state"],
  availabilityDetails: Scene["availabilityDetails"],
): Scene {
  return {
    ...things(
      scopeScene(unavailable(state, state, availabilityDetails)),
      (thing) => {
        if (!Object.hasOwn(unavailableRecords, thing.id)) return thing;
        return {
          ...thing,
          kind:
            thing.kind === "working" || thing.kind === "waiting"
              ? "stopped"
              : thing.kind,
          state: thing.state === "review" ? undefined : thing.state,
          amount: undefined,
          days: undefined,
          steps: undefined,
        };
      },
    ),
    unavailableRequests: {
      state,
      records: unavailableRecords,
      asker: question.asker,
      latestWork: "Writing how to change plans",
    },
    checks: frozenChecks(base.checks),
    planTasks: base.planTasks?.map((task) =>
      Object.hasOwn(unavailableRecords, task.id) &&
      state === "archived" &&
      task.state === "live"
        ? { ...task, state: "canceled" }
        : task,
    ),
  };
}

function withSteps(id: string, next: readonly Step[]): Scene {
  const tasks: readonly PlanTask[] = [
    ...planTasks.filter((task) => task.state !== "planned"),
    ...next
      .filter((step) => !step.proposed)
      .map((step): PlanTask => ({
        id: step.id,
        title: step.title,
        state: "planned",
        line: step.line,
        key: step.key,
        revision: step.revision,
        who: base.agent,
      })),
  ];
  return {
    ...base,
    id,
    steps: next,
    planTasks: tasks,
    tasks: tasks.length,
    plan: {
      ...fixture(base.plan),
      total: tasks.length,
      discovered: tasks.filter((entry) => (entry.revision ?? 1) >= 3).length,
    },
  };
}

const oneChapter: Chapter = {
  ...correcting,
  dates: "Nov 3–24",
  things: [checklist, disagree, correcting].flatMap(({ things }) => things),
  tasksDone: 2,
  tasksFailed: 1,
  notes: 6,
  events: [checklist, disagree, correcting].flatMap(
    ({ events }) => events ?? [],
  ),
};

const twelvePast = stress.chapters.slice(27, 39).map((chapter, index) => ({
  ...chapter,
  tasksDone: index < 6 ? 9 : 8,
}));

type SampleScene = Scene & {
  standing?: StandingLive;
  standingCatchUp?: GoalLiveViewProps["catchUp"];
  heldPick?: { ask: string; label: string };
  answerRace?: { ask: string; words: string };
};

type PublishedScene = GoalScene & Omit<SampleScene, keyof Scene>;

const examples: Record<string, SampleScene> = {
  "payment-gate": {
    ...base,
    id: "payment-gate",
    asks: [
      {
        ...payAsk,
        request: {
          ...payment,
          askBefore: "Ask before spending more than $1,000 on printing",
          stepUpHref: undefined,
          blocking: true,
        },
      },
      resultAsk,
      questionAsk,
    ],
  },
  after: base,

  "history-at-scale": {
    ...twoHundred,
    chapters: stress.chapters.slice(-39),
    planTasks: milestoneTasks(twoHundred),
  },
  "catch-up": base,
  "catch-up-request": base,
  "catch-up-chapter": base,
  "catch-up-exception": base,
  "catch-up-no-update": { ...base, pursuit: "paused" },
  "catch-up-all-seen": base,
  "catch-up-worst": {
    ...base,
    chapters: base.chapters.map((chapter) =>
      chapter.id === correcting.id
        ? {
            ...chapter,
            name: "Plan-sheet correction is underway for customer support, dispatch, billing and the launch team across every supported region",
            events: chapter.events?.map((entry) =>
              entry.kind === "update"
                ? {
                    ...entry,
                    name: "Plan-sheet correction is underway for customer support, dispatch, billing and the launch team across every supported region",
                  }
                : entry,
            ),
          }
        : chapter,
    ),
  },
  "achievement-motion": base,
  "offline-cached": {
    ...base,
    id: "offline-cached",
    offlineWithData: true,
  },
  waiting: base,
  overview: base,
  detail: base,
  older: base,
  selected: base,
  task: base,
  outline: base,
  "canvas-fit": base,
  "waiting-other": waitingOther,
  payment: base,
  result: base,
  question: base,
  "held-pick": { ...base, heldPick: { ask: "question", label: "Dec 12" } },
  "answer-race": {
    ...base,
    answerRace: {
      ask: "question",
      words: "Already answered by Elena Ortiz in chat at 10:24 AM",
    },
  },
  quiet,
  fifty: { ...fifty, planTasks: milestoneTasks(fifty) },
  "two-hundred": { ...twoHundred, planTasks: milestoneTasks(twoHundred) },
  done,
  finished,
  "claimed-done": claimedDone,
  "confirm-focused": { ...done, id: "confirm-focused", asks: [] },
  "claimed-focused": { ...claimedDone, id: "claimed-focused", asks: [] },
  "done-viewer": doneViewer,
  dropped,
  reopened,
  first,
  "before-plan": beforePlan,
  unassigned,
  paused,
  "paused-update": paused,
  revised,
  "out-of-plan": outside,
  proposed: base,
  suggest: base,
  sent: base,
  "picked-up": base,
  understood: base,
  addressed: base,
  "addressed-without-read-back": base,
  "addressed-with-decision": base,
  withdrawn: base,
  corrected: base,
  outdated: base,
  viewer: {
    ...base,
    id: "viewer",
    role: "viewer",
    reader: "Dana Brooks",
    readerId: "dana",
    readerPresence: undefined,
    asks: [],
    otherAsks: base.asks,
  },
  history: base,
  loading: unavailable("loading", "loading"),
  "not-found": unavailable("not-found", "missing"),
  "no-access": unavailable("no-access", "missing"),
  offline: unavailable("offline", "offline"),
  "read-only": {
    ...unavailable("read-only", "read-only"),
    otherAsks: base.asks,
  },
  moved: {
    ...unavailableGoal("moved", { destination: "Field Operations" }),
    canonicalHref: routePath("goal", {
      namespace: "rowanfield",
      space: "ops",
      key: "G-1",
    }),
  },
  archived: unavailableGoal("archived", {
    actor: world.me.name,
    date: "2026-11-25",
  }),
  removed: unavailableGoal("removed", {
    actor: world.me.name,
    date: "2026-11-25",
  }),
  "old-version": unavailable("old-version", "version-expired"),
  "kept-version": {
    ...unavailable("kept-version", "version-kept", {
      currentVersion: 1,
      newerVersion: 2,
    }),
    chapters: [checklist, { ...disagree, live: true, dates: "Since Nov 14" }],
    checks: frozenChecks(base.checks),
    steps: [],
    planTasks: undefined,
    plan: {
      number: 2,
      reason: "Check the published limits after the sheet ships.",
      difference: "+0 · 1 moved · 0 dropped",
      done: 2,
      total: 8,
      discovered: 0,
      previous: 1,
    },
    round: undefined,
  },
  blocked: {
    ...base,
    id: "blocked",
    status: "Blocked",
    why: "Waiting on Elena Ortiz for the approved regional pricing sheet",
    asks: [blockedAsk],
    chapters: [checklist, disagree, correcting, blockedChapter],
    planTasks: planTasks.map((task) =>
      task.id === printWaits.id || task.id === scheduleWaits.id
        ? { ...task, state: "planned", line: undefined }
        : task,
    ),
  },
  "zero-chapters": first,
  "one-chapter": { ...base, chapters: [oneChapter, live] },
  "three-chapters": base,
  "twelve-chapters": {
    ...stress,
    chapters: [...twelvePast, fixture(stress.chapters[39])],
  },
  "thirty-nine-chapters": stress,
  "no-next": withSteps("no-next", []),
  "one-next": withSteps("one-next", [fixture(steps[2])]),
  "seven-next": withSteps("seven-next", [...steps, ...extraSteps]),
  "one-check": { ...base, checks: [fixture(checks[0])] },
  "three-checks": base,
  "nine-checks": { ...base, checks: [...checks, ...stress.checks.slice(3, 9)] },
  "no-requests": quiet,
  "one-request": settle(
    settle(scopeScene(base), { ask: "result", verb: "Accepted", answer: "" }),
    { ask: "question", verb: "Answered", answer: "Dec 12", picked: true },
  ),
  "nine-requests": { ...base, asks: nineAsks, agents },
  "four-agents": {
    ...base,
    id: "four-agents",
    agents,
    tasks: 12,
    chapters: [
      checklist,
      disagree,
      correcting,
      {
        ...live,
        tasksOpen: 5,
        things: [
          ...live.things,
          { ...helpMap, who: "Quill" },
          { ...script, who: "Scout" },
        ],
      },
    ],
    plan: { ...fixture(base.plan), total: 12, discovered: 4 },
    planTasks: [
      ...planTasks,
      {
        id: helpMap.id,
        key: helpMap.key,
        title: helpMap.title,
        state: "live",
        who: "Quill",
        line: helpMap.line,
      },
      {
        id: script.id,
        key: script.key,
        title: script.title,
        state: "live",
        who: "Scout",
        line: script.line,
      },
    ],
  },
  worst: stress,
} satisfies Record<GoalLiveExample, SampleScene>;

const handoffActions = {
  "read-only": { href: base.spaceHref },
  moved: {
    href: routePath("goal", {
      namespace: "rowanfield",
      space: "ops",
      key: "G-1",
    }),
  },
  "version-kept": { href: goalHref },
  "version-expired": { href: goalHref },
};

const taskRuns: Readonly<Record<string, Thing["run"]>> = {
  "t-43": [
    { title: "Read the plan sheet", when: "Nov 24", state: "done" },
    { title: "Wrote the Plans section", when: "Nov 24", state: "done" },
    { title: "Placed the seat table", when: "1 h ago", state: "done" },
    { title: "Added phone support", when: "20 min ago", state: "done" },
    { title: "Writing how to change plans", when: "4 min ago", state: "live" },
  ],
  "t-29": [
    { title: "Read the partner list", when: "Nov 19", state: "done" },
    { title: "Drafted the kit pages", when: "Nov 20", state: "done" },
    {
      title: "Can’t open crew-launch-preview.key",
      when: "Nov 20",
      state: "stopped",
    },
  ],
};
const notes = [
  "Support reads the FAQ before anyone else does.",
  "Dispatchers call the app “the board”.",
  "Fleet buyers ask about phone hours first.",
] as const;
const taskStates = new Set(["working", "waiting", "stopped"]);

export function goalLiveAsksWithChat(
  asks: readonly Ask[],
  readerId: string,
  pursuingAgentId: string | undefined,
  connectionsFor: (request: Request) => readonly RequestChatConnection[],
  recipientFor?: (request: Request) => { name: string; id: string } | undefined,
): Ask[] {
  return asks.map((ask) => {
    const recipient = recipientFor?.(ask.request);
    const recipientId = recipient ? recipient.id : ask.waitsOnId;
    return {
      ...ask,
      waitsOn: recipient?.name ?? ask.waitsOn,
      waitsOnId: recipientId,
      chat:
        recipientId === readerId
          ? sampleRequestChat({
              request: ask.request,
              recipientId,
              askerId: ask.request.askerId,
              connections: connectionsFor(ask.request),
              authoringAgents: pursuingAgentId ? [pursuingAgentId] : undefined,
            })
          : undefined,
    };
  });
}

export const goalLiveActors = Object.fromEntries([
  ...[...world.people].map(({ name, initial }) => [
    name,
    { name, initials: initial },
  ]),
  ...world.agents.map(({ name, harness, tint }) => [
    name,
    { name, harness, tint },
  ]),
  ["Sam Okafor", { name: "Sam Okafor", initials: "SO" }],
]) as Readonly<Record<string, RoadActor>>;

function standingGoalSample(state: string): SampleScene {
  const fourteen =
    state === "standing-fourteen" || state === "standing-history";
  const dropped = state === "standing-dropped";
  const reopened = state === "standing-reopened";
  const catchingUp =
    state === "standing-catch-up" || state === "standing-catch-up-missing";
  const total = fourteen ? 14 : reopened ? 13 : 12;
  const startsAt = fourteen ? Date.UTC(2026, 7, 18) : Date.UTC(2026, 8, 1);
  const day = 86_400_000;
  const dateFormat = new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  });
  const instantAt = (week: number, offset = 0) =>
    startsAt + ((week - 1) * 7 + offset) * day;
  const dateAt = (week: number, offset = 0) =>
    dateFormat.format(instantAt(week, offset));
  const dayAt = (week: number, offset = 0) =>
    new Date(instantAt(week, offset)).toISOString().slice(0, 10);
  const grid = standingGrid(total, dayAt, dropped);
  const currentStart = dateAt(total);
  const periodEnd = dateAt(total, 6);
  const start = dateAt(1);
  const spaceHref = routePath("space", {
    namespace: "rowanfield",
    space: "ops",
  });
  const tasksHref = `${spaceHref}/tasks`;
  const goalHref = `${spaceHref}/goals/G-5`;
  const liveHref = `${goalHref}/live`;
  const ended = `Dropped ${dateAt(12, 6)}`;
  const reopenHeadline = `A new chapter began ${currentStart}`;
  const status = "On track";
  const agent = "Harbor";
  const owner = "Dana Brooks";
  const sponsor = "Sam Okafor";
  const missingRun = "No report run";
  const periods = [
    ...grid.periods,
    ...(grid.current ? [grid.current] : []),
  ].map((period) => {
    const { id, number: week, checks } = period;
    const live = !("state" in period);
    const outcome = live
      ? undefined
      : period.state === "missing"
        ? "update-missing"
        : period.state;
    const closed = week === 12 && (dropped || reopened);
    const missing = outcome === "update-missing";
    const failed = outcome === "failed";
    const median = checks["C-1"]?.value?.replace(/ h$/, " hours");
    const spend = live ? period.spend : period.spend?.amount;
    const tasksDone = live
      ? period.work.reduce((sum, { done }) => sum + done, 0)
      : Object.values(period.runs).reduce(
          (sum, run) => sum + (run?.runs ?? 0),
          0,
        );
    const name = live
      ? (period.headline ?? "")
      : missing
        ? standingPeriodWords[outcome]
        : failed
          ? median
            ? `Refunds took ${median}`
            : "Refund target missed"
          : week === 11
            ? "Refunds back under 48 hours"
            : "Refunds held under 48 hours";
    const things: Thing[] = live
      ? [
          {
            id: `${id}-refund-batch`,
            kind: "working",
            href: `${tasksHref}/T-311`,
            title: "Daily refund batch",
            line: "Working on today’s refunds",
            who: agent,
            steps: [2, 5],
          },
          {
            id: `${id}-report`,
            kind: "working",
            href: `${tasksHref}/T-315`,
            title: "Weekly report",
            line: `Report due ${periodEnd}`,
            who: agent,
            steps: [1, 3],
          },
        ]
      : failed
        ? [
            {
              id: `${id}-failed`,
              kind: "checked",
              state: "failed",
              title: "Refund target missed",
              line: median ? `${median} against 48 hours` : "",
              who: agent,
            },
          ]
        : [
            {
              id: `${id}-results`,
              kind: "made",
              title: missing ? "Daily batch results" : "Weekly report",
              line: missing
                ? missingRun
                : median
                  ? `Median refund time ${median}`
                  : "",
              who: agent,
            },
          ];
    if (week === 10 || week === 11) {
      const batchOutcomes = [
        ["Monday refund batch", "Refunds settled"],
        ["Tuesday refund batch", "Refunds settled"],
        ["Wednesday refund batch", "Refunds settled"],
        ["Thursday refund batch", "Refunds settled"],
        ["Friday refund batch", "Refunds settled"],
        ["Refund timing export", "Processing times recorded"],
      ];
      batchOutcomes.forEach(([title, line], result) => {
        if (title && line)
          things.push({
            id: `${id}-result-${String(result + 1)}`,
            kind: "made",
            title,
            line,
            who: agent,
          });
      });
    }
    const events: GoalChapterEvent[] | undefined =
      week === 11
        ? [
            {
              kind: "plan",
              key: `${id}-plan`,
              revision: 1,
              name: "Weekly refund plan",
              line: "Add a refund timing export",
              who: agent,
              date: dateAt(week, 1),
            },
            {
              kind: "update",
              key: `${id}-update`,
              revision: 1,
              name: "Refunds are back on pace",
              line: status,
              health: "onTrack",
              who: agent,
              date: dateAt(week, 5),
            },
            {
              kind: "update",
              key: `${id}-update`,
              revision: 2,
              name,
              line: status,
              health: "onTrack",
              detail: { lead: status, excerpt: name },
              who: agent,
              date: dateAt(week, 6),
            },
          ]
        : live && reopened
          ? [
              {
                kind: "reopen",
                key: `${id}-reopen`,
                revision: 1,
                name: reopenHeadline,
                line: ended,
                who: owner,
                date: currentStart,
              },
            ]
          : undefined;
    const chapter: SampleChapter = {
      id,
      href: `${liveHref}?at=${String(week)}`,
      periodNumber: week,
      name,
      dates: `Week ${String(week)}${live ? ` · since ${dateAt(week)}` : ""}`,
      tasksDone,
      notes: 0,
      live,
      spend:
        spend === undefined
          ? undefined
          : `$${String(spend)} ${live ? "so far · $60 weekly budget" : "reported"}`,
      by: live || missing ? undefined : agent,
      ended: closed && reopened ? ended : undefined,
      events,
      things,
    };
    return {
      week,
      outcome,
      chapter,
      detail: missing ? missingRun.toLowerCase() : undefined,
    };
  });
  const earlierPeriods = periods.slice(0, -8).map(({ chapter }) => chapter);
  const chapters = periods.slice(-8).map(({ chapter }) => chapter);
  const completed = periods.filter(({ outcome }) => outcome !== undefined);
  const rhythm: StandingLive["rhythm"] = {
    held: completed.filter(({ outcome }) => outcome === "held").length,
    periods: completed.length,
    exceptions: completed.flatMap(({ week, outcome, detail }) =>
      outcome === "failed" || outcome === "update-missing"
        ? [{ period: `wk ${String(week)}`, state: outcome, detail }]
        : [],
    ),
    pace: "spend 90% of this week’s pace",
  };
  const lastSeenChapterId = catchingUp ? periods[8]?.chapter.id : undefined;
  const looked = periods.findIndex(
    ({ chapter }) => chapter.id === lastSeenChapterId,
  );
  const changed =
    looked >= 0
      ? periods.slice(looked + 1).filter(({ chapter }) => !chapter.live)
      : [];
  const changes = changed.map(({ week, chapter, outcome, detail }) => ({
    week,
    chapter,
    outcome,
    detail,
    results: chapter.things.filter(({ kind }) => kind === "made").length,
    updates: (chapter.events ?? []).filter(({ kind }) => kind === "update"),
    plan: (chapter.events ?? []).filter(({ kind }) => kind === "plan").length,
  }));
  const latest = changes.findLast(({ updates }) => updates.length > 0);
  const missing = changes.find(({ outcome }) => outcome === "update-missing");
  const standingCatchUp: GoalLiveViewProps["catchUp"] =
    latest && missing
      ? {
          lastSeenAt: {
            dateTime: "2026-11-10T12:00:00Z",
            ageMinutes: 13 * 24 * 60,
            counts: {
              updates: changes.reduce(
                (total, { updates }) => total + updates.length,
                0,
              ),
              plan: changes.reduce((total, { plan }) => total + plan, 0),
              results: changes.reduce(
                (total, { results }) => total + results,
                0,
              ),
              missedWeek: missing.week,
            },
          },
          latestUpdate: {
            chapterId: latest.chapter.id,
            headline: latest.chapter.name,
            author: agent,
            statedHealth: "onTrack",
            healthHref: goalHref,
          },
          chapterDigests: changes.map(
            ({ chapter, outcome, detail, results, plan }) => ({
              id: chapter.id,
              facts: {
                kind: "standing",
                results,
                plan,
                missing:
                  outcome === "update-missing" ? (detail ?? "") : undefined,
                spend: chapter.spend,
              },
            }),
          ),
          exceptions: [
            {
              id: missing.chapter.id,
              text: missing.detail ?? "",
              kind: "missed",
              week: missing.week,
            },
          ],
          onMarkAllSeen: undefined,
        }
      : undefined;
  return {
    ...base,
    decisionScope: {
      organizationId: world.org.id,
      spaceId: "space-demo-2",
      goalId: "goal-demo-2",
    },
    id: "G-5",
    key: "G-5",
    goal: "Keep refunds under 48\u00a0h",
    goalHref,
    liveHref,
    spaceHref,
    stopHref: `${goalHref}?ask-sponsor-to-stop`,
    agent,
    agentId: "harbor",
    agents: agents
      .filter(({ name }) => name === agent)
      .map((actor) => ({ ...actor, sponsor })),
    owner,
    sponsor,
    role: "member",
    status: dropped ? "Dropped" : status,
    why: dropped
      ? ended
      : reopened
        ? reopenHeadline
        : "Refunds are under 48 hours",
    tone: "ok",
    since: start,
    due: periodEnd,
    startLabel: start,
    round: undefined,
    plan: undefined,
    planTasks: undefined,
    tasks: chapters.at(-1)?.things.length ?? 0,
    asks: [],
    chapters,
    checks: [],
    steps: [],
    endState: dropped ? "dropped" : undefined,
    ended: dropped ? ended : undefined,
    reported: "This week",
    reopened: reopened
      ? { date: currentStart, who: owner, previousEnd: ended }
      : undefined,
    lastSeenChapterId,
    standing: {
      rhythm,
      periodEnd,
      earlierPeriods: earlierPeriods.map((chapter) =>
        scopeChapter(chapter, "ops"),
      ),
      ...(dropped ? {} : { grid }),
    },
    standingCatchUp,
  };
}

export function goalLiveSample(state: string): PublishedScene {
  if (Object.hasOwn(standingStories, state))
    return scopeScene(standingGoalSample(state));
  const scene = examples[state] ?? base;
  const active = goalLiveAsksWithChat(
    scene.asks,
    scene.readerId,
    scene.agentId,
    (request) => sampleRequestConnections(request.target.spaceId),
  );
  const chapters = scene.chapters.map((chapter, index) => ({
    ...chapter,
    href: `https://lorebay.example.com${scene.goalHref}/live?at=${String(index + 1)}`,
    notesList: notes.slice(0, chapter.notes),
    things: chapter.things.map((thing): Thing => {
      const associated = [...active, ...(scene.otherAsks ?? [])].find(
        ({ about }) => about.includes(thing.id),
      );
      const standardAsk = base.asks.find(({ about }) =>
        about.includes(thing.id),
      );
      const ownFiles =
        thing.key === "T-19"
          ? thing.files?.map((file) => ({
              ...file,
              name:
                requested.find(({ name }) => name === file.name)?.title ??
                file.name,
            }))
          : thing.files;
      const wasWaiting = thing.id === "t-print" || thing.id === "t-22";
      const hasAnswer =
        thing.id === "t-22" &&
        thing.kind !== "waiting" &&
        thing.days?.length === 1;
      return {
        ...thing,
        files: ownFiles,
        testStates:
          thing.key === "T-19"
            ? tested.map(({ state }) => (state === "claimed" ? "says" : state))
            : undefined,
        href: taskStates.has(thing.kind)
          ? base.spaceHref + "/tasks/" + (thing.key ?? thing.id)
          : undefined,
        requestId: associated?.id ?? standardAsk?.id,
        requestGroup: hasAnswer
          ? "answered"
          : wasWaiting
            ? "waiting"
            : undefined,
        answeredDate: hasAnswer ? thing.days?.[0] : undefined,
        run: taskRuns[thing.id],
        repair:
          thing.id === "t-29"
            ? "Harbor proposes to make the preview as a PDF"
            : undefined,
      };
    }),
  }));
  const plannedTasks = scene.planTasks;
  const liveThings = chapters.at(-1)?.live
    ? (chapters.at(-1)?.things ?? [])
    : [];
  const progress = plannedTasks?.reduce(
    (counts, task) => {
      if (task.state === "live") counts.underWay++;
      if (task.state === "planned") counts.planned++;
      if (task.state === "failed") counts.failed++;
      if (task.state === "canceled") counts.canceled++;
      return counts;
    },
    { underWay: 0, planned: 0, failed: 0, canceled: 0 },
  );
  const liveExceptions = [
    ...scene.checks
      .filter(({ state }) => state === "failed")
      .map(({ name }) => `${name} · Failed check`),
    ...liveThings
      .filter(({ outside }) => outside)
      .map(({ title }) => `${title} · Outside the plan`),
    ...liveThings
      .filter(
        ({ kind, outside }) =>
          !outside && (kind === "stopped" || kind === "waiting"),
      )
      .map(
        ({ title, kind }) =>
          `${title} · ${kind === "stopped" ? "Failed" : "Waiting"}`,
      ),
  ];
  const merged = {
    ...scene,
    asks: active,
    chapters,
    availabilityAction: scene.surface
      ? handoffActions[scene.surface as keyof typeof handoffActions]
      : undefined,
    keptVersion: scene.surface === "version-kept",
    plan: scene.plan && {
      ...scene.plan,
      discoveredSince: 1,
      progress,
      liveExceptions,
    },
    planTasks: plannedTasks,
    unassigned: scene.pursuit === "unassigned",
    endState:
      scene.id === "dropped"
        ? ("dropped" as const)
        : scene.tone === "done"
          ? ("achieved" as const)
          : undefined,
    lastSeenChapterId: chapters.at(-3)?.id,
    finishException: "Plan limits failed",
    finishDecision: "You decide buyer clarity",
    steps: scene.steps.map((step) => ({
      ...step,
      symbol: step.id === "s-publish" ? ("page" as const) : undefined,
    })),
    confirmation: scene.confirmation && {
      ...scene.confirmation,
      request: confirmAsk,
    },
    pursuitPrompt: scene.pursuitPrompt && {
      ...scene.pursuitPrompt,
      href: scene.pursuitPrompt.href,
      connectHref: routePath("agent", { name: "connect" }),
    },
  };
  return scopeScene(merged);
}

export function goalConfirmationRecord(goal: GoalListGoal) {
  const request = goal.request;
  if (
    goal.finished ||
    request?.kind !== "confirm" ||
    request.spaceId !== goal.spaceId ||
    request.goalKey !== goal.key ||
    (request.goalId !== undefined && request.goalId !== goal.id)
  )
    return;
  const evidence = request.confirmation;
  if (
    !evidence ||
    !Number.isInteger(evidence.revision) ||
    evidence.revision < 1 ||
    evidence.revision !== evidence.preview.revision
  )
    return;
  const preview = evidence.preview;
  if (preview.checks.length !== goal.checks.length) return;
  const checks = preview.checks.flatMap((row) => {
    const check = goal.checks.find(({ id }) => id === row.key);
    if (!check || check.title !== wordsOf(row.wording)) return [];
    if (
      row.state === "claimed_pass"
        ? check.state !== "claimed" || !check.proof
        : check.state !== "passed"
    )
      return [];
    return [row];
  });
  if (
    checks.length !== goal.checks.length ||
    new Set(checks.map(({ key }) => key)).size !== checks.length
  )
    return;
  return {
    request,
    revision: evidence.revision,
    preview,
    ownerPasses: checks
      .filter(({ state }) => state === "claimed_pass")
      .map(({ key }) => key),
  };
}

function withGoalConfirmation(
  scene: PublishedScene,
  goal: GoalListGoal,
): PublishedScene {
  const record = goalConfirmationRecord(goal);
  if (!record) return scene;
  const { request, revision, preview } = record;
  const checks = preview.checks.map((row) => ({
    key: row.key,
    text: wordsOf(row.wording),
    by: row.source,
    when: row.state_line,
    proof: row.evidence.map(({ label }) => label).join(" · "),
    href: row.evidence.at(0)?.url ?? undefined,
    claim: row.state === "claimed_pass" ? row.state_line : undefined,
    needsOwnerPass: row.state === "claimed_pass",
  }));
  const evidence = {
    revision,
    preview,
    checks,
    effects: preview.effects,
    effect: preview.effects.join(" · "),
    spend: preview.spend.join(" · "),
  };
  const ask: Ask = {
    ...confirmAsk,
    who: request.asker,
    age: request.age,
    goalId: goal.id,
    title: request.question,
    short: request.question,
    figure: undefined,
    waitsOn: request.decider,
    waitsOnId: goal.ownerId,
    request: {
      id: request.id,
      recordId: request.recordId,
      kind: "Goal decision",
      asker: request.asker,
      askerId: request.askerId,
      assignedToId: goal.ownerId,
      age: request.age,
      minutes: request.minutes,
      question: request.question,
      target: {
        section: "goals",
        spaceId: goal.spaceId,
        objectKey: goal.key,
        objectId: goal.id,
        href: goal.href,
        title: goal.title,
      },
      assignedTo: request.decider,
      submittedVersion: revision,
      goalAction: "confirm",
      achievement: evidence,
    },
  };
  return {
    ...scene,
    id: goal.id,
    decisionScope: { ...scene.decisionScope, goalId: goal.id },
    endState: undefined,
    ended: undefined,
    owner: goal.owner,
    confirmation: {
      ...evidence,
      href: requestHref(ask.request) ?? goal.href,
      request: ask,
    },
    asks: [...scene.asks.filter(({ id }) => id !== ask.id), ask],
  };
}

export function addressedGoalLive(
  goal: GoalListGoal,

  anchor: string,
) {
  const research =
    goal.href ===
    routePath("goal", {
      namespace: "rowanfield",
      space: "research",
      key: "G-3",
    });
  const customerStories =
    goal.spaceId === "research" &&
    goal.key === "G-2" &&
    (goal.finished === "Achieved" || Boolean(goalConfirmationRecord(goal)));
  if (
    !research &&
    !customerStories &&
    goal.href !==
      routePath("goal", { namespace: "rowanfield", space: "crew", key: "G-1" })
  )
    return;
  const history = historySample(research ? "finished" : "default");
  const historyChapters = (customerStories ? [] : [...history.chapters])
    .reverse()
    .map((chapter): Chapter => ({
      id: chapter.id.replace("chapter-", "ch"),
      name: chapter.title,
      dates: chapter.dates,
      by: chapter.author,
      notes: 0,
      tasksDone: 0,
      things: chapter.events.map((event): Thing => ({
        id: historyEventId(chapter.id, event.time),
        title: event.text,
        line: event.quote ?? event.text,
        kind: event.version ? "decided" : "checked",
        who: event.author,
        date: event.time,
        revision: event.version,
      })),
    }));
  if (research || customerStories) {
    const scene: SampleScene = {
      decisionScope: {
        organizationId: world.org.id,
        spaceId: "space-demo-3",
        goalId: goal.id,
      },
      id: goal.id,
      key: goal.key,
      goal: goal.title,
      goalHref: goal.href,
      liveHref: goal.href + "/live",
      spaceHref: routePath("space", {
        namespace: "rowanfield",
        space: "research",
      }),
      tone: goal.finished ? "done" : "ok",
      status: goal.finished ?? goal.health ?? history.status.label,
      why: goal.reason,
      agent: goal.agent?.name ?? history.chapters[0]?.author ?? goal.owner,
      agentId: goal.agent?.id,
      sponsor: goal.agent?.sponsor ?? goal.owner,
      owner: goal.owner,
      reader: world.me.name,
      readerId: "elena",
      since: historyChapters[0]?.dates ?? "",
      due: goal.due ?? "",
      startLabel: historyChapters[0]?.dates ?? "",
      endState: goal.finished === "Achieved" ? "achieved" : undefined,
      ended: goal.finishedOn,
      chapters: historyChapters,
      checks: goal.checks.map((check, index) => ({
        id: check.id,
        key: "C-" + String(index + 1),
        name: check.title,
        words: check.finding || check.summary,
        state:
          check.state === "claimed" || check.state === "says"
            ? "says"
            : check.state === "passed" || check.state === "failed"
              ? check.state
              : "unchecked",
      })),
      tasks: 0,
      more: 0,
      milestones: [],
      asks: [],
      steps: [],
    };
    return withGoalConfirmation(scopeScene(scene), goal);
  }
  const current =
    goal.finished === "Achieved"
      ? {
          ...goalLiveSample("finished"),
          why: goal.reason,
          ended: goal.finishedOn,
        }
      : withGoalConfirmation(goalLiveSample("default"), goal);
  const retained = ready.things.find((item) => item.id === anchor);
  return {
    ...current,
    chapters: current.chapters.map((chapter, index) => {
      const events = historyChapters.find((entry) => entry.id === chapter.id);
      const selectedEvent = events?.things.find((item) => item.id === anchor);
      const extra =
        selectedEvent ?? (retained && index === 3 ? retained : undefined);
      return extra && !chapter.things.some((item) => item.id === extra.id)
        ? {
            ...chapter,
            things: [...chapter.things, { ...extra, spaceId: current.spaceId }],
          }
        : chapter;
    }),
  };
}
