import { requiredFixture } from "./required-fixture";
import { routePath, matchRoute } from "../routes";
import { taskQuestionBinding } from "../views/spaces/outlines/task-live-view/model";
import { sampleBases } from "./ways-in";
import {
  sampleRequestChatHint,
  sampleRequestConnections,
} from "./request-chat";
import { world } from "@lorebay/ui/story-data";
import type { RoadActor } from "@lorebay/ui/goal-live-road";
import type {
  TaskLiveAddress,
  TaskLiveAnswer,
  TaskLiveChapter as Chapter,
  TaskLiveChild as Child,
  TaskLiveFile as LiveFile,
  TaskLiveQuestion as Question,
  TaskLiveRecord as LiveRecord,
  TaskLiveScene as Scene,
  TaskLiveSuggestion,
} from "../views/spaces/outlines/task-live-view/model";
import { taskAddress } from "./task-address";
import {
  atVersion,
  type FileRecord,
} from "../views/spaces/tasks/task-page/files-model";
import { recordsFor, readDocument, withPreview } from "./task-files";
import { firstReturn, headline, question, tested } from "./task-rows";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import type { Request } from "../views/spaces/requests/request";
import { goalName, shelfCheckpoint, type TaskAuthority } from "./space-tasks";

const crew = { namespace: world.org.slug, space: "crew" };
const reviewScope = { spaceId: crew.space, taskId: "T-19" };
const workScope = { spaceId: crew.space, taskId: "T-43" };
const canonical = taskAddress({ key: "T-19", space: "crew" });
function firstVersion(file: FileRecord): FileRecord {
  const retained = atVersion(file, 1);
  return {
    ...reviewScope,
    id: retained.id,
    title: retained.title,
    kind: retained.kind,
    group: retained.group,
    version: 1,
    summary: retained.summary,
    place: retained.place,
    filename: retained.filename,
    document: readDocument(retained, 1),
  };
}
const reviewFiles: LiveFile[] = recordsFor("review", false).map((file) => ({
  ...file,
  paper: file.url ? undefined : readDocument(file),
  versions:
    file.group === "review"
      ? [
          {
            version: 1,
            chapter: "2",
            record: firstVersion(file),
          },
          { version: 2, chapter: "3" },
        ]
      : file.version
        ? [{ version: file.version, chapter: "3" }]
        : [],
}));
function fixture<T>(record: T | undefined): T {
  if (record === undefined) throw new Error("Missing task live view fixture");
  return record;
}

const faq = fixture(reviewFiles.find((file) => file.title === "Crew FAQ"));

function record(
  id: string,
  title: string,
  kind: LiveRecord["kind"],
  actor = "Harbor",
  extras?: Partial<LiveRecord>,
): LiveRecord {
  return {
    id,
    key: id,
    revision: 1,
    title,
    kind,
    actor,
    when: "Nov 24",
    ...extras,
  };
}

function fileRecord(file: LiveFile, version = file.version): LiveRecord {
  return record(`F-${file.id}`, file.title, "file", "Harbor", {
    revision: version ?? 1,
    fileId: file.id,
    detail: file.summary,
    mark: file.draft
      ? `Version ${String(version)} · Draft`
      : version
        ? `Version ${String(version)}`
        : "Link",
  });
}

const picked = record(
  "D-2",
  "Use the plan sheet for every limit",
  "decision",
  "Harbor",
  {
    key: undefined,
    detail:
      "The Crew plan sheet gives the user limits and which plans include phone support.",
    deadEnd: "Pricing page · It disagrees with the plan sheet.",
    linkTo: "V-1",
    when: "Nov 20",
  },
);
const checks = tested.map((item) =>
  record(item.id, item.title, "check", item.who ?? "Harbor", {
    when: item.when?.startsWith("Nov") ? item.when : "Nov 24",
    detail: item.evidence ?? undefined,
    mark: {
      passed: "Checked",
      claimed: "Claimed pass",
      failed: "Failed",
      unchecked: "Not run",
    }[item.state],
    linkTo: item.id === "V-1" ? "D-2" : undefined,
  }),
);
const release = record(
  "E-14",
  "Harbor sent version 2 for review",
  "event",
  "Harbor",
  { detail: headline, when: "Nov 24" },
);
const returnRecord = record(
  "A-2",
  "Attempt 2 · Changes requested",
  "attempt",
  firstReturn.who,
  {
    detail: firstReturn.words,
    mark: firstReturn.tag,
    when: firstReturn.when,
  },
);
const faqChapters: Chapter[] = [
  {
    id: "1",
    title: "Compared the Crew plan and pricing page",
    time: "Nov 18",
    records: [
      picked,
      record("E-1", "Harbor started the task", "event", "Harbor", {
        when: "Nov 18",
      }),
    ],
    notes: [
      "Prices stay out until the pricing page agrees with the plan sheet.",
    ],
  },
  {
    id: "2",
    title: "Drafted the FAQ and emails",
    time: "Nov 20",
    records: [
      returnRecord,
      ...reviewFiles
        .filter((file) => file.group === "review")
        .map((file) => fileRecord(file, 1)),
    ],
    notes: ["Support uses the FAQ and emails together."],
  },
  {
    id: "3",
    title: "Matched all three files to the plan sheet",
    time: "Nov 24",
    records: [
      release,
      ...checks,
      ...reviewFiles.map((file) => fileRecord(file)),
    ],
    notes: [
      "Publishing comes after review.",
      "Answer 9 depends on the phone-support change.",
    ],
  },
];

const help: LiveFile = {
  ...workScope,
  ...faq,
  id: "help-draft",
  place: undefined,
  title: "Help center page",
  summary: "Draft Crew and Fleet answers for the Plans section",
  version: 1,
  draft: true,
  versions: [{ version: 1, chapter: "3" }],
};
const pull: LiveFile = {
  ...workScope,
  id: "help-pr",
  kind: "link",
  group: "links",
  title: "Help center update",
  summary: "Pull request open",
  asOf: "Nov 25, 10:20 AM",
  sourceMark: "R",
  versions: [],
  url: "https://github.com/",
  live: true,
};
const workChapters: Chapter[] = [
  {
    id: "1",
    title: "Found where readers look for plan limits",
    time: "9:58 AM",
    records: [
      record("E-1", "Harbor started the task", "event", "Harbor", {
        when: "9:58 AM",
      }),
    ],
    notes: ["Plans and billing is the existing help-center section."],
  },
  {
    id: "2",
    title: "Checked the help center against the plan",
    time: "10:16 AM",
    records: [picked],
    notes: ["The plan sheet uses the name Fleet."],
  },
  {
    id: "3",
    title: "Writing how to change plans",
    time: "10:41 AM",
    records: [
      record("E-4", "Harbor opened the draft", "event", "Harbor", {
        when: "10:41 AM",
        detail: help.summary,
      }),
      record("B-1", "Time break", "break", "Harbor", { when: "11:20 AM" }),
      record(
        "FND-1",
        "The regional limits still need a source",
        "finding",
        "Harbor",
        {
          when: "11:23 AM",
          mark: "No evidence linked",
          detail: "Harbor found a difference but has not linked evidence.",
        },
      ),
      fileRecord(help),
      fileRecord(pull),
    ],
    notes: [
      "Keep the Crew and Fleet answers together.",
      "Check publishing permissions before opening the page.",
    ],
  },
];

const primaryQuestion: Question = {
  ...workScope,
  id: "R-19",
  kind: "question",
  version: 1,
  title: "Should I publish the Crew and Fleet answers together?",
  short: "Publish the answers together?",
  asker: "Harbor",
  askerId: "harbor",
  answerer: "Elena Ortiz",
  answererId: "elena",
  age: "25 min",
  why: "The current Help Center has one Plans section for both tiers.",
  meanwhile: "I’m checking links in the draft.",
  fallback: "If I don’t hear by 3:00 PM, I’ll leave the draft unpublished.",
  chat: true,
  options: [
    { id: "together", label: "Publish together", recommended: true },
    { id: "separate", label: "Publish separately" },
  ],
};
const helpCenterQuestionChat = {
  requestId: "R-19",
  id: "harbor",
  name: "Harbor",
  sponsor: "Elena Ortiz",
  sponsorId: "elena",
};
const amountQuestion: Question = {
  ...workScope,
  id: "R-20",
  kind: "question",
  version: 1,
  title: "Should I keep the US price out of the Help Center?",
  short: "Keep the US price out?",
  asker: "Harbor",
  askerId: "harbor",
  answerer: "Elena Ortiz",
  answererId: "elena",
  age: "8 min",
  why: "The Fleet annual estimate is $1,240,000.00 and Finance is still reviewing it.",
  meanwhile: "I’m finishing the answers that give the plan limits.",
  chat: false,
  amount: "$1,240,000.00",
  options: [
    { id: "omit", label: "Keep it out", recommended: true },
    { id: "include", label: "Include it" },
  ],
};
const proposal = {
  ...workScope,
  id: "KP-17",
  title: "Knowledge change",
  target: "Crew plans › Support by tier",
  effect: "Give agents the approved Crew and Fleet support wording.",
  approver: "Elena Ortiz",
  chapter: "3",
};
const children: Child[] = [
  {
    id: "T-44",
    key: "T-44",
    spaceId: crew.space,
    href: routePath("task_live", { ...crew, key: "T-44" }),
    title: "Check article links",
    headline: "Four links opened",
    status: "Done",
    chapter: "3",
    actor: "Tide",
  },
  {
    id: "T-45",
    key: "T-45",
    spaceId: crew.space,
    href: routePath("task_live", { ...crew, key: "T-45" }),
    title: "Check regional limits",
    headline: "Needs the regional plan sheet",
    status: "Waiting",
    waitingOn: "Priya Nair",
    chapter: "3",
    actor: "Quill",
  },
  {
    id: "T-46",
    key: "T-46",
    spaceId: crew.space,
    href: routePath("task_live", { ...crew, key: "T-46" }),
    title: "Check support wording",
    headline: "Permissions blocked the check",
    status: "Failed",
    chapter: "3",
    actor: "Scout",
  },
  {
    id: "T-47",
    key: "T-47",
    spaceId: crew.space,
    href: routePath("task_live", { ...crew, key: "T-47" }),
    title: "Proofread the Help Center draft",
    headline: "Live draft open",
    status: "Working",
    chapter: "3",
    actor: "Lark",
  },
];

const review: Scene = {
  id: reviewScope.taskId,
  spaceId: reviewScope.spaceId,
  key: "T-19",
  title: "Crew FAQ and emails",
  href: canonical,
  liveHref: routePath("task_live", { ...crew, key: reviewScope.taskId }),
  goalHref: routePath("goal", { ...crew, key: "G-1" }),
  review: { title: "Check answers 4 and 9", question, headline },
  status: "To review",
  agent: "Harbor",
  sponsor: "Miles Carter",
  viewer: "Elena Ortiz",
  viewerId: "elena",
  goal: "Crew launch",
  elapsed: "6 days",
  started: "Nov 18",
  updated: "1 day ago",
  liveAge: "1 day",
  attempt: 2,
  version: 2,
  tested,
  chapters: faqChapters,
  files: reviewFiles,
  requests: [],
  children: [],
  canSuggest: false,
  canReview: true,
};
const working: Scene = {
  ...review,
  id: workScope.taskId,
  key: "T-43",
  title: "Help center page",
  href: routePath("task", { ...crew, key: workScope.taskId }),
  liveHref: routePath("task_live", { ...crew, key: workScope.taskId }),
  review: undefined,
  status: "Working",
  elapsed: "1 h 25 min",
  started: "9:58 AM",
  updated: "4 min ago",
  liveAge: "42 min",
  attempt: 1,
  version: undefined,
  steps: { done: 4, total: 7 },
  tested: [],
  chapters: workChapters,
  files: [help, pull],
  canSuggest: true,
  canReview: false,
  presence: [
    { id: "Elena Ortiz", name: "Elena Ortiz", initials: "E" },
    { id: "Miles Carter", name: "Miles Carter", initials: "M" },
  ],
};
const waiting: Scene = {
  ...working,
  status: "Waiting on a person",
  requests: [primaryQuestion],
};
const ended: Scene = {
  ...review,
  status: "Done",
  terminal: "done",
  verdict: "accepted",
  verdictBy: "Elena Ortiz",
  verdictWhen: "Nov 25, 10:24 AM",
  canReview: false,
};
const returned: Scene = {
  ...review,
  status: "Working",
  attempt: 3,
  canSuggest: true,
  canReview: false,
  verdict: "returned",
  verdictBy: "Elena Ortiz",
  verdictWhen: "Nov 25, 10:24 AM",
  verdictReason:
    "Link the plan sheet from answer 9, so support can show where it says Fleet only.",
};

const headlines = [
  "Found the right Plans section",
  "Checked the public Help Center",
  "Compared the Crew and Fleet pages",
  "Matched labels to the plan sheet",
  "Collected links for the article",
  "Checked the answers with Support",
  "Revised the account examples",
  "Read the questions from dispatchers",
  "Rechecked users and phone support",
  "Prepared the draft for review",
  "Added the latest Help Center links",
];
function chapterRun(count: number): Chapter[] {
  return Array.from({ length: count }, (_, index) => {
    const id = String(index + 1);
    return {
      id,
      title:
        index + 1 === count
          ? "Writing how to change plans"
          : fixture(headlines[index % headlines.length]),
      time: `Nov ${String((index % 23) + 2)}`,
      notes:
        index % 3 ? [] : ["The supporting draft stays with this checkpoint."],
      records:
        index + 1 === count
          ? fixture(workChapters[2]).records
          : [
              record(
                `E-${String(index + 20)}`,
                "Harbor saved this checkpoint",
                "event",
                "Harbor",
                { when: `Nov ${String((index % 23) + 2)}` },
              ),
            ],
    };
  });
}

const longTitle =
  "Checking which Crew and Fleet support conditions apply to dispatch teams with several service regions";
const worstRecords: LiveRecord[] = Array.from({ length: 200 }, (_, index) =>
  record(
    `V-${String(index + 10)}`,
    index === 0
      ? "地域ごとのプランの上限とサポート条件を確認する"
      : `Check ${String(index + 1)} · Help Center plan wording`,
    "check",
    index % 2 ? "Harbor" : "Priya Nair",
    {
      mark: index % 13 === 0 ? "Failed" : "Checked",
      detail:
        "Crew and Fleet wording checked against the published plan sheet.",
    },
  ),
);
const extraFiles = recordsFor("many", false)
  .slice(0, 9)
  .map((file) => ({
    ...file,
    versions: file.version ? [{ version: file.version, chapter: "3" }] : [],
    paper: file.url ? undefined : readDocument(file),
  }));
const first: Scene = {
  beforeFirst: true,
  ...working,
  elapsed: "3 min",
  liveAge: "3 min",
  files: [],
  steps: undefined,
  chapters: [
    {
      id: "1",
      title: "Starting · since 9:58 AM",
      time: "9:58 AM",
      records: [],
      notes: [],
    },
  ],
};

export type TaskLiveState =
  | "default"
  | "working"
  | "waiting"
  | "open-question"
  | "other"
  | "other-no-chat"
  | "two"
  | "held"
  | "answered"
  | "answer-race"
  | "review"
  | "returned"
  | "ended"
  | "failed"
  | "canceled"
  | "children"
  | "arrivals"
  | "paused"
  | "resumed"
  | "outline"
  | "phone"
  | "overview"
  | "detail"
  | "older"
  | "first"
  | "one"
  | "twelve"
  | "long"
  | "caption"
  | "dead-end"
  | "no-files"
  | "one-file"
  | "nine-files"
  | "files"
  | "file"
  | "download-only"
  | "evidence"
  | "proposal"
  | "proposal-open"
  | "proposal-decided"
  | "suggest"
  | "suggest-sent"
  | "suggest-picked-up"
  | "suggest-addressed"
  | "suggest-declined"
  | "suggest-outdated"
  | "history"
  | "full-screen"
  | "catchup"
  | "loading"
  | "offline"
  | "not-found"
  | "no-access"
  | "removed"
  | "archived"
  | "moved"
  | "read-only"
  | "viewer"
  | "kept-version"
  | "expired-version"
  | "worst-case";

const movedTaskHref = routePath("task", {
  namespace: "rowanfield",
  space: "ops",
  key: "T-43",
});

const sources: Partial<Record<TaskLiveState, Scene>> = {
  default: review,
  working,
  waiting,
  "open-question": waiting,
  other: {
    ...waiting,
    requests: [
      { ...primaryQuestion, answerer: "Miles Carter", answererId: "miles" },
    ],
  },
  "other-no-chat": {
    ...waiting,
    requests: [
      {
        ...primaryQuestion,
        answerer: "Miles Carter",
        answererId: "miles",
        chat: false,
      },
    ],
  },
  two: {
    ...waiting,
    requests: [{ ...amountQuestion, asker: "Miles Carter" }, primaryQuestion],
  },
  held: waiting,
  answered: waiting,
  "answer-race": waiting,
  review,
  returned,
  ended,
  failed: {
    ...working,
    status: "Failed",
    terminal: "failed",
    reason: "Harbor lost access to the draft.",
    canSuggest: false,
  },
  canceled: {
    ...working,
    status: "Canceled",
    terminal: "canceled",
    reason: "Miles Carter canceled this run after the launch date moved.",
    canSuggest: false,
  },
  children: { ...working, children },
  arrivals: {
    ...working,
    chapters: chapterRun(12),
    newCheckpoints: 3,
    showNewCheckpoints: true,
  },
  paused: { ...working, newCheckpoints: 3 },
  resumed: { ...working, newCheckpoints: 3 },
  outline: review,
  phone: waiting,
  overview: working,
  detail: working,
  older: working,
  first,
  one: { ...working, chapters: [fixture(workChapters[2])] },
  twelve: { ...working, chapters: chapterRun(12) },
  long: { ...working, chapters: chapterRun(39) },
  caption: {
    ...working,
    chapters: workChapters.map((chapter) =>
      chapter.id === "2" ? { ...chapter, title: longTitle } : chapter,
    ),
  },
  "dead-end": working,
  "no-files": {
    ...working,
    files: [],
    chapters: workChapters.map((chapter) => ({
      ...chapter,
      records: chapter.records.filter((item) => item.kind !== "file"),
    })),
  },
  "one-file": {
    ...working,
    files: [help],
    chapters: workChapters.map((chapter) => ({
      ...chapter,
      records: chapter.records.filter(
        (item) => item.kind !== "file" || item.fileId === help.id,
      ),
    })),
  },
  "nine-files": {
    ...working,
    files: extraFiles,
    chapters: workChapters.map((chapter) =>
      chapter.id === "3"
        ? {
            ...chapter,
            records: [
              ...chapter.records.filter((item) => item.kind !== "file"),
              ...extraFiles.map((file) => fileRecord(file)),
            ],
          }
        : chapter,
    ),
  },
  files: review,
  file: review,
  "download-only": {
    ...working,
    files: [
      ...working.files,
      {
        ...withPreview(
          fixture(
            recordsFor("mixed", false, workScope).find(
              ({ id }) => id === "archive",
            ),
          ),
        ),
        versions: [],
      },
    ],
  },
  evidence: review,
  proposal: { ...working, proposal },
  "proposal-open": { ...working, proposal },
  "proposal-decided": { ...working, proposal },
  history: review,
  "full-screen": working,
  catchup: { ...working, newCheckpoints: 3 },
  loading: review,
  offline: review,
  "not-found": review,
  "no-access": review,
  removed: {
    ...working,
    notice: {
      kind: "removed",
      text: "A checkpoint was removed. The rest of the run is here.",
    },
    chapters: [
      fixture(workChapters[0]),
      {
        id: "2",
        title: "Checkpoint removed",
        time: "10:16 AM",
        records: [],
        notes: [],
      },
      fixture(workChapters[2]),
    ],
  },
  archived: {
    ...working,
    notice: {
      kind: "archived",
      text: "Jordan Ellis archived this space on Nov 25. Lorebay disconnected the task.",
    },
    status: "Canceled",
    terminal: "canceled",
    reason: "Disconnected by Lorebay.",
    canSuggest: false,
  },
  moved: {
    ...working,
    notice: {
      kind: "moved",
      text: "This task moved to Ops & support.",
      destination: {
        label: "Go to the task",
        href: `${movedTaskHref}/live`,
      },
    },
    href: movedTaskHref,
    liveHref: `${movedTaskHref}/live`,
  },
  "read-only": {
    ...waiting,
    notice: {
      kind: "read-only",
      text: "This space is read-only while changes are on hold. Ask a space lead to lift the hold.",
    },
    canSuggest: false,
  },
  viewer: {
    ...waiting,
    viewer: "Dana Brooks",
    viewerId: "dana",
    canSuggest: false,
  },
  "kept-version": {
    ...review,
    notice: {
      kind: "kept-version",
      text: "You’re viewing version 1.",
      destination: {
        label: "Go to the current version",
        href: review.liveHref,
      },
    },
    status: "Returned",
    attempt: 1,
    version: 1,
    canReview: false,
    files: reviewFiles.flatMap((file) => {
      const first = file.versions.find(({ version }) => version === 1);
      return first?.record ? [{ ...first.record, versions: [first] }] : [];
    }),
    chapters: faqChapters.slice(0, 2),
    tested: [],
  },
  "expired-version": {
    ...review,
    notice: {
      kind: "expired-version",
      text: "Version 1 is no longer kept. This is the current version.",
      destination: {
        label: "Go to the current version",
        href: review.liveHref,
      },
    },
  },
};

function withChapterLinks(scene: Scene): Scene {
  return {
    ...scene,
    chapters: scene.chapters.map((chapter) => ({
      ...chapter,
      href: new URL(
        `${scene.liveHref}?at=${encodeURIComponent(chapter.id)}`,
        sampleBases.web,
      ).href,
    })),
  };
}

/** Gives each sample agent's name its tool, as the server does for each record. */
export function withHarnesses(scene: Scene): Scene {
  const of = (name: string) => taskLiveActors[name]?.harness;
  return {
    ...scene,
    harness: of(scene.agent),
    chapters: scene.chapters.map((chapter) => ({
      ...chapter,
      records: chapter.records.map((entry) => ({
        ...entry,
        harness: of(entry.actor),
      })),
    })),
    requests: scene.requests.map((ask) => ({
      ...ask,
      askerHarness: of(ask.asker),
    })),
    children: scene.children.map((child) => ({
      ...child,
      harness: of(child.actor),
    })),
    tested: scene.tested.map((item) => ({
      ...item,
      harness: item.who === undefined ? undefined : of(item.who),
    })),
  };
}

export function isTaskOutlineRequest(
  { target, kind }: Request,
  spaceId: string,
  key: string,
) {
  return (
    kind === "Question" &&
    target.spaceId === spaceId &&
    target.section === "tasks" &&
    target.objectKey === key &&
    target.href === taskAddress({ key, space: spaceId })
  );
}

export function taskLiveFromRecord(
  task: Task,
  reader: TaskAuthority,
  space: { id: string; href: string },
  status: Task["status"] = task.status,
): Scene {
  const place = matchRoute(space.href)?.params;
  if (!place?.namespace || !place.space)
    throw new Error("Missing task space address");
  const params = {
    namespace: place.namespace,
    space: place.space,
    key: task.key,
  };
  const href = routePath("task", params);
  const checkpoint = task.checkpoint ?? shelfCheckpoint(task);
  return withChapterLinks({
    id: task.id,
    spaceId: task.spaceId,
    key: task.key,
    title: task.title,
    href,
    liveHref: routePath("task_live", params),
    status:
      status === "canceled"
        ? "Canceled"
        : status === "waiting"
          ? "Waiting on a person"
          : "Working",
    terminal: task.status === "canceled" ? "canceled" : undefined,
    reason: task.status === "canceled" ? task.reason : undefined,
    agent: task.agent,
    sponsor: task.sponsor,
    viewer: reader.name,
    viewerId: reader.id,
    goal: task.goal ? (task.goalLabel ?? goalName(task.goal, space.id)) : "",
    goalHref: task.goal
      ? routePath("goal", { ...params, key: task.goal })
      : href,
    elapsed: checkpoint?.elapsed ?? task.age ?? "",
    started: "Nov 24",
    updated: checkpoint?.updatedAge ?? task.age ?? "",
    liveAge: task.age ?? "",
    attempt: 1,
    tested: [],
    chapters: [
      {
        id: "1",
        title: checkpoint?.headline ?? task.reason,
        time: "Nov 24",
        records: [],
        notes: [task.reason],
      },
    ],
    files: [],
    requests: (task.status === "canceled" ? [] : (task.requests ?? [])).flatMap(
      (ask): Question[] => {
        if (!ask.answerer) return [];
        return [
          {
            taskId: ask.taskId,
            taskRecordId: task.recordId,
            spaceId: ask.spaceId,
            id: ask.id,
            recordId: ask.recordId,
            kind:
              ask.kind === "approval"
                ? "approval"
                : ask.kind === "answer"
                  ? "question"
                  : "request",
            title: ask.title,
            short: ask.short,
            asker: ask.who,
            answerer: ask.answerer,
            age: ask.age ?? task.age ?? "",
            why: task.reason,
            meanwhile: ask.meanwhile ?? "",
            fallback: ask.fallback,
            chat: false,
            options: ask.options ?? [],
          },
        ];
      },
    ),
    children: [],
    canSuggest: reader.writable,
    canReview: false,
  });
}

export function taskLiveSample(state: TaskLiveState): Scene {
  if (state !== "worst-case") {
    const scene = sources[state] ?? working;
    return withChapterLinks({
      ...scene,
      requests: scene.requests.map((request) => ({
        ...request,
        chatHint:
          scene.viewerId === request.answererId && request.chat
            ? sampleRequestChatHint({
                request: { asker: request.asker, kind: "Question" },
                recipientId: request.answererId,
                readerId: scene.viewerId,
                askerId: request.askerId,
                connections:
                  request.id === helpCenterQuestionChat.requestId &&
                  request.answererId === helpCenterQuestionChat.sponsorId
                    ? [helpCenterQuestionChat]
                    : sampleRequestConnections(scene.href.split("/")[2] ?? ""),
              })
            : undefined,
      })),
    });
  }
  const chapters = chapterRun(39).map((chapter, index) =>
    index === 37
      ? { ...chapter, title: longTitle }
      : index === 38
        ? { ...chapter, records: [...chapter.records, ...worstRecords] }
        : chapter,
  );
  return withChapterLinks({
    ...working,
    title: "Help center page for dispatchers in Central Europe and 東アジア",
    chapters,
    requests: [
      {
        ...amountQuestion,
        title:
          "Should I include $1,240,000.00 in the regional pricing example?",
        short: "Include the regional estimate?",
      },
    ],
    status: "Waiting on a person",
    children,
    newCheckpoints: 3,
    presence: [
      { id: "Elena Ortiz", name: "Elena Ortiz", initials: "E" },
      {
        id: "Alexandria Catherine van den Berg",
        name: "Alexandria Catherine van den Berg",
        initials: "A",
      },
      { id: "佐藤 美咲", name: "佐藤 美咲", initials: "佐" },
    ],
  });
}

export function initialTaskAddress(
  state: TaskLiveState,
  scene: Scene,
): TaskLiveAddress {
  const earlier = state === "older" || state === "dead-end";
  const address: TaskLiveAddress = {
    mode:
      state === "outline" || state === "phone" || state === "catchup"
        ? "outline"
        : "canvas",
    zoom: state === "overview" ? 0 : earlier || state === "detail" ? 2 : 1,
    fullScreen: state === "full-screen",
    chapterId: earlier ? scene.chapters[1]?.id : undefined,
    version: state === "expired-version" ? 1 : scene.version,
  };
  if (
    [
      "open-question",
      "held",
      "answered",
      "answer-race",
      "other",
      "other-no-chat",
    ].includes(state) &&
    scene.requests[0]
  )
    address.selection = { kind: "request", id: scene.requests[0].id };
  else if (state === "review") address.selection = { kind: "result" };
  else if (state === "files") address.selection = { kind: "files" };
  else if (state === "file") address.selection = { kind: "file", id: faq.id };
  else if (state === "download-only")
    address.selection = { kind: "file", id: "archive" };
  else if (state === "evidence") {
    const record = checks.at(-1);
    if (record)
      address.selection = {
        kind: "record",
        id: record.id,
        revision: record.revision,
      };
  } else if (state === "proposal-open")
    address.selection = { kind: "proposal" };
  else if (state === "history") address.selection = { kind: "history" };
  else if (state.startsWith("suggest"))
    address.selection = {
      kind: "suggest",
      id: picked.id,
      revision: picked.revision,
    };
  return address;
}

export function initialTaskAnswer(
  state: TaskLiveState,
): Record<string, TaskLiveAnswer> {
  if (state !== "held" && state !== "answered" && state !== "answer-race")
    return {};
  return {
    "R-19": {
      subject: requiredFixture(
        taskQuestionBinding(world.org.slug, primaryQuestion),
        "primary task question",
      ),
      text: state === "answer-race" ? "Publish separately" : "Publish together",
      status: state === "held" ? "held" : "recorded",
      remainingSeconds: state === "held" ? 10 : undefined,
      when: "10:24 AM",
      channel: state === "answer-race" ? "in their own chat" : "on the web",
    },
  };
}

const suggestionStatuses: Partial<
  Record<TaskLiveState, TaskLiveSuggestion["status"]>
> = {
  "suggest-sent": "Sent",
  "suggest-picked-up": "Picked up",
  "suggest-addressed": "Addressed",
  "suggest-declined": "Declined",
  "suggest-outdated": "Outdated",
};
export function initialTaskSuggestion(
  state: TaskLiveState,
): TaskLiveSuggestion | undefined {
  const status = suggestionStatuses[state];
  if (!status) return undefined;
  const receipts: TaskLiveSuggestion["receipts"][number][] = [
    { stage: "Sent", when: "10:24 AM" },
  ];
  if (status !== "Sent" && status !== "Outdated")
    receipts.push({ stage: "Picked up", when: "10:29 AM" });
  const changed = workChapters[2]?.records[0];
  if (status === "Addressed")
    receipts.push({ stage: "Addressed", when: "10:41 AM", changed });
  if (status === "Declined")
    receipts.push({ stage: "Declined", when: "10:41 AM" });
  return {
    ...workScope,
    id: "help-center-suggestion",
    readerId: world.me.personal,
    author: { id: world.me.personal, name: world.me.name, kind: "person" },
    canWithdraw: status === "Sent",
    text: "Keep the user limit next to the plan name.",
    anchor: picked,
    status,
    receipts,
    note:
      status === "Declined"
        ? "The approved Help Center heading already gives the plan name."
        : undefined,
  };
}

export const taskLiveActors = Object.fromEntries<RoadActor>([
  ...world.people.map((person): [string, RoadActor] => [
    person.name,
    { name: person.name, initials: person.initial },
  ]),
  ...world.agents.map((agent): [string, RoadActor] => [
    agent.name,
    { name: agent.name, harness: agent.harness, tint: agent.tint },
  ]),
]);
