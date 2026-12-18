import type { TaskPageViewProps } from "../views/spaces/tasks/task-page/task-page-view";
import type { FileRecord } from "../views/spaces/tasks/task-page/files-model";
import type { HistoryChapter } from "../views/spaces/tasks/task-page/history/history";
import type { Scene, Tested } from "../views/spaces/tasks/task-page/model";
import type {
  EarlierVerdict,
  ResultChoice,
  TabId,
} from "../views/spaces/tasks/task-page/use-task";
import { routePath } from "../routes";
import { scenes } from "./task-rows";

const agentFact = (agent: string) => ({
  id: "agent",
  label: "Agent",
  value: agent,
  who: agent,
});

const doneScene: Scene = {
  ...scenes.delivered,
  id: "T-61",
  key: "T-61",
  title: "Plan changes for the launch brief",
  headline: undefined,
  facts: [agentFact("Lark")],
};

const workingScene: Scene = {
  ...scenes.working,
  id: "T-62",
  spaceId: "crew",
  key: "T-62",
  space: "crew",
  title: "Rollout notes for support",
  facts: [agentFact("Harbor")],
};

const abandonedScene: Scene = {
  ...workingScene,
  why: "Updated 5 h ago",
};

const failedScene: Scene = {
  ...scenes.failed,
  id: "T-63",
  key: "T-63",
  title: "Crew launch preview from the shared deck",
  facts: [agentFact("Harbor")],
  ask: undefined,
};

const canceledScene: Scene = {
  id: "T-64",
  spaceId: "crew",
  kind: "canceled",
  word: "Canceled",
  tone: "quiet",
  why: "Priya Nair canceled it on Nov 24",
  statusBy: "Priya Nair",
  key: "T-64",
  title: "Partner one-pager",
  space: "crew",
  viewer: "Elena Ortiz",
  agent: "Quill",
  sponsor: "Priya Nair",
  comments: 0,
  facts: [agentFact("Quill")],
};

const agentCanceledScene: Scene = {
  ...canceledScene,
  why: "Ended on Nov 24",
  statusBy: undefined,
};

const rolloutDoneScene: Scene = {
  ...scenes.delivered,
  id: "T-62",
  key: "T-62",
  title: "Rollout notes for support",
  agent: "Harbor",
  headline: undefined,
  facts: [agentFact("Harbor")],
};

const viewerReviewScene: Scene = {
  id: "T-71",
  spaceId: "crew",
  kind: "result",
  status: "to review",
  word: "To review",
  tone: "wait",
  why: "Waiting on Elena · T-71 · Review · 2 h",
  key: "T-71",
  title: "Help center navigation and support schedule",
  space: "crew",
  viewer: "Nina Patel",
  agent: "Harbor",
  sponsor: "Elena Ortiz",
  role: "viewer",
  headline:
    "Updated help center links and added weekday support hours to the sidebar.",
  comments: 0,
  facts: [
    agentFact("Harbor"),
    {
      id: "wait",
      label: "Waiting on",
      value: "Elena",
      sub: "T-71 · Review · 2 h",
      keepSub: true,
      who: "Elena Ortiz",
    },
  ],
};

const panelNoReviewerScene: Scene = {
  ...rolloutDoneScene,
  id: "T-72",
  key: "T-72",
  title: "Release checklist for support",
  word: "Delivered",
  tone: "ok",
  why: "Finished on Nov 25",
  noReviewerReason: "No reviewer has been requested yet for this result.",
};

const compareV2Scene: Scene = {
  id: "T-73",
  spaceId: "crew",
  kind: "result",
  status: "to review",
  word: "To review",
  tone: "wait",
  why: "Waiting on Elena · T-73 · Review · 1 h",
  key: "T-73",
  title: "Onboarding guide and portal redirect",
  space: "crew",
  viewer: "Elena Ortiz",
  agent: "Harbor",
  sponsor: "Elena Ortiz",
  role: "owner",
  headline:
    "Updated all onboarding guide links and verified the live portal redirect.",
  comments: 0,
  facts: [
    agentFact("Harbor"),
    {
      id: "wait",
      label: "Waiting on",
      value: "Elena",
      sub: "T-73 · Review · 1 h",
      keepSub: true,
      who: "Elena Ortiz",
    },
  ],
};

const compareV1Scene: Scene = {
  ...compareV2Scene,
  status: "returned",
  word: "Returned",
  tone: "risk",
  agent: "Lark",
  statusBy: "Elena Ortiz",
  verdictChannel: "on the web",
  verdictWords: true,
  why: "Elena Ortiz returned v1 · Needs evidence · Nov 24",
  headline: "First draft of the onboarding guide and portal redirect notes.",
  facts: [agentFact("Lark")],
};

const reworkCurrentScene: Scene = {
  id: "T-74",
  spaceId: "crew",
  kind: "now",
  status: "working",
  word: "Working",
  tone: "live",
  why: "Updated 4 m ago",
  key: "T-74",
  title: "Verify portal staging redirect",
  space: "crew",
  viewer: "Elena Ortiz",
  agent: "Harbor",
  sponsor: "Elena Ortiz",
  role: "owner",
  comments: 0,
  facts: [agentFact("Harbor")],
};

const reworkV1Scene: Scene = {
  ...reworkCurrentScene,
  kind: "result",
  status: "returned",
  word: "Returned",
  tone: "risk",
  agent: "Lark",
  statusBy: "Elena Ortiz",
  verdictChannel: "on the web",
  verdictWords: true,
  why: "Elena Ortiz returned v1 · Needs evidence · Nov 24",
  headline: "Initial staging checklist from Lark.",
  facts: [agentFact("Lark")],
};

const checkErrorScene: Scene = {
  ...compareV2Scene,
  id: "T-75",
  key: "T-75",
  title: "Verify staging portal links",
  viewer: "Elena Ortiz",
  headline: "Added staging links across every onboarding note.",
};

export const servedReleased: ReadonlySet<string> = new Set(["space_pages"]);

export const servedScenes: Record<string, Scene> = {
  "served-done": doneScene,
  "served-links": doneScene,
  "served-working": workingScene,
  "served-failed": failedScene,
  "served-failed-details": failedScene,
  "served-canceled": canceledScene,
  "served-canceled-side-effects": agentCanceledScene,
  "served-checkpoints": doneScene,
  "served-more": workingScene,
  "served-more-loading": workingScene,
  "served-more-failed": rolloutDoneScene,
  "served-many": workingScene,
  "served-cancel-pending": abandonedScene,
  "served-cancel-confirm": abandonedScene,
  "served-cancel-refused": abandonedScene,
  "served-viewer": viewerReviewScene,
  "served-viewer-panel": viewerReviewScene,
  "served-panel-no-reviewer": panelNoReviewerScene,
  "served-empty-tested": rolloutDoneScene,
  "served-compare": compareV2Scene,
  "served-rework": reworkCurrentScene,
  "served-check-error": checkErrorScene,
};

const doneMarkdown = `## What changed

Crew now includes up to 25 users, and phone support moves to Fleet.

### Before the brief goes out

1. Confirm the user limit with the plan owner.
2. Replace the old phone-support line in the FAQ.
3. Send the brief to the field team on Monday.

| Plan | Users | Support |
| --- | --- | --- |
| Starter | 5 | Email, business hours |
| Crew | 25 | Email, same day |
| Fleet | 100 and up | Phone and email, 24 hours |

The brief reads these values from \`plans.json\`:

\`\`\`json
{ "crew": { "users": 25, "support": "email" }, "fleet": { "users": 100, "support": "phone" } }
\`\`\``;

const workingMarkdown = `Drafted the support macros for the Crew launch.

- Refund requests: reply with the 14-day window and the portal link
- Plan questions: point to the table in the FAQ

Still to write: the Fleet phone-support macro.`;

const rolloutMarkdown = `## Crew rollout notes

Support can answer every launch question from these notes.

- Refund requests: reply with the 14-day window and the portal link
- Plan questions: point to the table in the FAQ
- Phone support: Fleet only, 24 hours a day`;

const reviewGuideMarkdown = `## Onboarding notes

Support can share these updated links directly from the sidebar.

- Password resets: send people to the self-serve reset page
- Portal redirects: point older bookmarks to the live dashboard
- Hours banner: show weekday support hours in the footer`;

const canceledMarkdown = `Finished two of the five sections before the task was canceled.

- Overview: drafted
- Pricing: drafted
- Contacts: not started`;

const failedFile: FileRecord = {
  id: "launch-deck",
  spaceId: "crew",
  taskId: "T-63",
  title: "Crew launch deck",
  filename: "crew-launch.odp",
  kind: "deck",
  group: "support",
  size: 2_411_724,
  summary: "Shared by Miles on Nov 23",
};

const doneFile: FileRecord = {
  id: "plans-json",
  spaceId: "crew",
  taskId: "T-61",
  title: "plans.json",
  filename: "plans.json",
  kind: "document",
  group: "review",
  size: 1280,
  summary: "Plan limits the brief reads",
};

const doneLinks: FileRecord[] = [
  {
    id: "plan-sheet",
    spaceId: "crew",
    taskId: "T-61",
    title: "Crew plan sheet",
    kind: "link",
    group: "links",
    summary: "Source for user limits and support",
    host: "sheets.rowanfield.example",
    url: "https://sheets.rowanfield.example/crew/plan",
  },
  {
    id: "plan-limits",
    spaceId: "crew",
    taskId: "T-61",
    title: "help.rowanfield.example/plans/limits?plan=crew",
    kind: "link",
    group: "links",
    summary: "",
    host: "help.rowanfield.example",
    url: "https://help.rowanfield.example/plans/limits?plan=crew",
  },
];

function checkpoints(
  key: string,
  agent: string,
  rows: readonly [string, string, string][],
): HistoryChapter[] {
  return rows.map(([headline, when, words], index) => ({
    number: index + 1,
    headline,
    when: `Nov 25, ${when}`,
    dateTime: `2026-11-25T${when}:00+01:00`,
    author: agent,
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key,
      }) + `?at=${String(index + 1)}`,
    records: [
      {
        id: `note-${String(index + 1)}`,
        title: headline,
        words,
        author: agent,
      },
    ],
  }));
}

const workingHistory = checkpoints("T-62", "Harbor", [
  [
    "Read the Crew launch notes",
    "09:14",
    "Collected the plan limits and the support hours.",
  ],
  [
    "Drafted the refund macro",
    "09:41",
    "Refund requests get the 14-day window and the portal link.",
  ],
  [
    "Drafted the plan-question macro",
    "10:03",
    "Plan questions point to the table in the FAQ.",
  ],
  [
    "Started the Fleet phone-support macro",
    "10:22",
    "Waiting on the phone-support wording before finishing.",
  ],
]);

const doneHistory = checkpoints("T-61", "Lark", [
  ["Collected the plan limits", "08:50", "Read the plan sheet and the FAQ."],
  ["Wrote the brief", "09:30", "Summarized what changed for Crew and Fleet."],
  [
    "Checked the table against the plan sheet",
    "09:58",
    "Users and support hours match.",
  ],
]);

type ServedCheckpoint = [
  headline: string,
  when: string,
  body?: string,
  steps?: [done: number, of: number],
];

function servedChapters(
  agent: string,
  rows: readonly ServedCheckpoint[],
): HistoryChapter[] {
  return rows.map(([headline, when, body, steps], index) => {
    const [day = "", time = ""] = when.split(", ");
    return {
      // The server gives a task's first checkpoint chapter number 2.
      number: index + 2,
      headline,
      when,
      dateTime: `2026-11-${day.slice(-2)}T${time}:00+01:00`,
      author: agent,
      body,
      steps: steps && { done: steps[0], of: steps[1] },
    };
  });
}

const briefChapters = servedChapters("Lark", [
  ["Read the plan sheet", "Nov 25, 08:31"],
  [
    "Collected the plan limits",
    "Nov 25, 08:50",
    `Read the plan sheet and the FAQ. They disagree on one line.

- Plan sheet: Crew covers up to 25 users
- FAQ, answer 4: Crew covers up to 20 users`,
    [1, 3],
  ],
  [
    "Wrote the brief",
    "Nov 25, 09:30",
    "Summarized what changed for Crew and Fleet, with the steps to finish before it goes out.",
    [2, 3],
  ],
  [
    "Checked the table against the plan sheet",
    "Nov 25, 09:58",
    `Every row matches the plan sheet.

| Plan | Users | Support | Checked against |
| --- | --- | --- | --- |
| Starter | 5 | Email, business hours | Plan sheet, row 2 |
| Crew | 25 | Email, same day | Plan sheet, row 3 |
| Fleet | 100 and up | Phone and email, 24 hours | Plan sheet, row 4 |`,
    [3, 3],
  ],
]);

const rolloutChapters = servedChapters("Harbor", [
  ["Read the Crew launch notes", "Nov 24, 08:42"],
  [
    "Collected the plan limits",
    "Nov 24, 08:58",
    "Crew covers up to 25 users. Fleet starts at 100.",
    [1, 9],
  ],
  [
    "Listed last month’s top support questions",
    "Nov 24, 09:20",
    `Read 140 tickets from October. Three questions make up most of them.

1. Refunds after a plan change
2. Which plan includes phone support
3. Adding a user over the limit`,
  ],
  [
    "Grouped the questions by plan",
    "Nov 24, 09:47",
    "Starter asks about limits, Crew about refunds and Fleet about phone hours.",
    [2, 9],
  ],
  ["Asked the plan owner about the refund window", "Nov 24, 10:05"],
  [
    "Confirmed the 14-day refund window",
    "Nov 24, 11:32",
    "The window starts on the day the plan changes, not on the invoice date.",
  ],
  [
    "Drafted the refund macro",
    "Nov 24, 11:58",
    "Refund requests get the 14-day window and the portal link.",
    [3, 9],
  ],
  ["Shortened the refund macro to three sentences", "Nov 24, 12:20"],
  [
    "Drafted the plan-question macro",
    "Nov 24, 13:41",
    "Plan questions point to the table in the FAQ.",
    [4, 9],
  ],
  [
    "Checked the macro links against the FAQ",
    "Nov 24, 14:02",
    "Two links pointed to the old pricing page. Both now open the FAQ table.",
  ],
  [
    "Wrote the steps for adding a user",
    "Nov 24, 14:36",
    "An owner or admin adds the user. At the limit, the page offers the next plan.",
    [5, 9],
  ],
  ["Compared the steps with the live page", "Nov 24, 15:10"],
  [
    "Started the Fleet phone-support macro",
    "Nov 24, 15:44",
    "Waiting on the phone-support wording before finishing.",
  ],
  ["Asked Fleet support for their phone hours", "Nov 24, 16:08"],
  [
    "Added the Fleet phone hours",
    "Nov 25, 08:15",
    "Fleet customers can call 24 hours a day, every day.",
    [6, 9],
  ],
  [
    "Wrote the answer for Crew customers who call",
    "Nov 25, 08:33",
    "Crew has no phone support. The macro offers a same-day email reply.",
  ],
  [
    "Collected the macros in one page",
    "Nov 25, 08:57",
    "Each macro has its question, its reply and the plan it covers.",
    [7, 9],
  ],
  ["Fixed two plan names", "Nov 25, 09:06"],
  [
    "Tried the macros on ten October tickets",
    "Nov 25, 09:38",
    "Nine tickets needed no edits. One asked for a refund on two plans at once.",
    [8, 9],
  ],
  [
    "Added a line for refunds on two plans",
    "Nov 25, 09:52",
    "Each plan has its own 14-day window, and one reply covers both.",
  ],
  ["Asked support leads to read the page", "Nov 25, 10:04"],
  [
    "Took in the support leads’ edits",
    "Nov 25, 10:31",
    "Moved the portal link to the first line of the refund macro.",
  ],
  ["Checked spelling and plan names", "Nov 25, 10:40"],
  [
    "Added the date support can start using the macros",
    "Nov 25, 10:48",
    "Support can use them from Monday, when the launch email goes out.",
  ],
  ["Linked the notes from the support home page", "Nov 25, 10:55"],
  [
    "Finished the rollout notes",
    "Nov 25, 11:02",
    "All macros are in one page, checked against the plan sheet.",
    [9, 9],
  ],
]);

const loadedChapters = 20;
const lastLoadedChapter = loadedChapters + 1;

/** Tasks whose checkpoints arrive a page at a time. */
export const servedOutlines: Partial<
  Record<
    string,
    {
      chapters: readonly HistoryChapter[];
      loaded: number;
      open: number;
      start?: "loading" | "failed";
    }
  >
> = {
  "served-checkpoints": {
    chapters: briefChapters,
    loaded: briefChapters.length,
    open: 3,
  },
  "served-more": {
    chapters: rolloutChapters,
    loaded: loadedChapters,
    open: lastLoadedChapter,
  },
  "served-more-loading": {
    chapters: rolloutChapters,
    loaded: loadedChapters,
    open: lastLoadedChapter,
    start: "loading",
  },
  "served-more-failed": {
    chapters: rolloutChapters,
    loaded: loadedChapters,
    open: lastLoadedChapter,
    start: "failed",
  },
  "served-many": {
    chapters: rolloutChapters,
    loaded: loadedChapters,
    open: 11,
  },
};

type ServedCancel = { preview?: string; error?: string; refused?: boolean };

const cancelPreview: ServedCancel = {
  preview:
    "Cancel T-62? This closes its record but cannot stop its agent. The person it acts for is told why.",
};

/** What the server answers to each press in turn. A press past the last one stays pending. */
export const servedCancels: Partial<Record<string, readonly ServedCancel[]>> = {
  "served-cancel-pending": [],
  "served-cancel-confirm": [cancelPreview],
  "served-cancel-refused": [
    cancelPreview,
    {
      preview: cancelPreview.preview,
      error:
        "T-62 isn’t abandoned, so only its agent ends it. Stopping happens in its agent’s own chat.",
      refused: true,
    },
  ],
};

const rolloutSoFar: TaskPageViewProps["content"] = {
  now: { result: workingMarkdown },
};

export const servedContent: Partial<
  Record<string, TaskPageViewProps["content"]>
> = {
  "served-done": {
    delivered: { markdown: doneMarkdown },
    history: doneHistory,
  },
  "served-links": {
    delivered: { markdown: doneMarkdown },
    history: doneHistory,
  },
  "served-working": {
    now: {
      headline: "Started the Fleet phone-support macro",
      result: workingMarkdown,
      drafts: [
        {
          id: "support-macros",
          label: "support-macros.md",
          kind: "document",
          size: 6_144,
        },
        {
          id: "support-macros-export",
          label: "support-macros-export.zip",
          kind: "archive",
          size: 2_411_724,
          unscanned: true,
        },
      ],
    },
    history: workingHistory,
  },
  "served-failed": {
    failed: {
      failure:
        "The shared launch deck needs a password, and none was given with the task.",
    },
  },
  "served-failed-details": {
    failed: {
      failure:
        "The shared launch deck needs a password, and none was given with the task.",
      tried: "Used the workspace default deck password twice without access.",
      needs: "The shared deck password from the launch lead.",
      next: "Run the preview export once the password is shared.",
    },
  },
  "served-canceled": {
    canceled: { actor: "Priya Nair", result: canceledMarkdown },
  },
  "served-canceled-side-effects": {
    canceled: {
      actor: "Quill",
      why: "The launch webinar moved to next month.",
      sideEffect: "Removed the draft blog post from the staging branch.",
      result: canceledMarkdown,
    },
  },
  "served-checkpoints": { delivered: { markdown: doneMarkdown } },
  "served-more": rolloutSoFar,
  "served-more-loading": rolloutSoFar,
  "served-more-failed": { delivered: { markdown: rolloutMarkdown } },
  "served-many": rolloutSoFar,
  "served-cancel-pending": rolloutSoFar,
  "served-cancel-confirm": rolloutSoFar,
  "served-cancel-refused": rolloutSoFar,
  "served-viewer": { delivered: { markdown: reviewGuideMarkdown } },
  "served-viewer-panel": { delivered: { markdown: reviewGuideMarkdown } },
  "served-panel-no-reviewer": { delivered: { markdown: reviewGuideMarkdown } },
  "served-empty-tested": { delivered: { markdown: reviewGuideMarkdown } },
  "served-compare": { delivered: { markdown: reviewGuideMarkdown } },
  "served-rework": {
    now: {
      headline: "Re-running staging redirect smoke tests",
      headlineBy: "Harbor",
      result: reviewGuideMarkdown,
      chapters: [
        {
          number: 1,
          when: "Nov 25, 11:05",
          headline: "Opened staging token environment",
        },
        {
          number: 2,
          when: "Nov 25, 11:18",
          headline: "Re-running staging redirect smoke tests",
          state: "live",
        },
      ],
    },
  },
  "served-check-error": { delivered: { markdown: reviewGuideMarkdown } },
};

const viewerMultiTested: readonly Tested[] = [
  {
    id: "V-1",
    title: "Sidebar navigation order matches help center index",
    state: "passed",
    stateLine: "Checked",
    claimedOutcome: "pass",
    evidence: "https://checks.rowanfield.example/runs/help-navigation",
    outcomes: [
      {
        id: "o-1",
        pass: true,
        by: { kind: "agent", id: "harbor", name: "Harbor" },
        at: "Nov 25, 09:42",
        evidence: "https://checks.rowanfield.example/runs/help-navigation",
        note: "Automated check verified every link.",
        independent: false,
      },
      {
        id: "o-2",
        pass: true,
        by: { kind: "person", id: "miles", name: "Miles Carter" },
        at: "Nov 25, 10:15",
        note: "Confirmed against routes.json on staging.",
        independent: true,
      },
    ],
  },
  {
    id: "V-2",
    title: "Long verification report resolves for all onboarding pages",
    state: "claimed",
    stateLine: "Claimed pass",
    claimedOutcome: "pass",
    evidence:
      "https://checks.rowanfield.example/builds/onboarding-verification-2026-11-25/reports/help-navigation-and-redirects/long-verification-run-report-output.html",
    outcomes: [
      {
        id: "o-3",
        pass: true,
        by: { kind: "agent", id: "harbor", name: "Harbor" },
        at: "Nov 25, 09:44",
        evidence:
          "https://checks.rowanfield.example/builds/onboarding-verification-2026-11-25/reports/help-navigation-and-redirects/long-verification-run-report-output.html",
        independent: false,
      },
    ],
  },
  {
    id: "V-3",
    title: "Live production webhook smoke test after deploy",
    state: "unchecked",
    stateLine: "Not run",
    claimedOutcome: "not_run",
    outcomes: [],
  },
  {
    id: "V-4",
    title: "Support hours banner matches weekday schedule",
    state: "failed",
    stateLine: "Failed",
    claimedOutcome: "fail",
    outcomes: [
      {
        id: "o-4",
        pass: false,
        by: { kind: "agent", id: "harbor", name: "Harbor" },
        at: "Nov 25, 09:45",
        note: "Staging banner showed old weekend hours.",
        independent: false,
      },
      {
        id: "o-5",
        pass: false,
        by: { kind: "person", id: "priya", name: "Priya Nair" },
        at: "Nov 25, 10:22",
        note: "Needs updated weekday hours line.",
        independent: true,
      },
    ],
  },
];

const compareV1Tested: readonly Tested[] = [
  {
    id: "V-1",
    title: "Portal redirect resolves cleanly without extra login hop",
    state: "failed",
    stateLine: "Failed",
    claimedOutcome: "pass",
    evidence: "https://checks.rowanfield.example/runs/v1-redirect",
    outcomes: [
      {
        id: "c-1",
        pass: true,
        by: { kind: "agent", id: "lark", name: "Lark" },
        at: "Nov 24, 15:10",
        evidence: "https://checks.rowanfield.example/runs/v1-redirect",
        independent: false,
      },
      {
        id: "c-2",
        pass: false,
        by: { kind: "person", id: "elena", name: "Elena Ortiz" },
        at: "Nov 24, 16:02",
        note: "Needs the live staging link instead of localhost.",
        independent: true,
      },
    ],
  },
];

const reworkV1Tested: readonly Tested[] = [
  {
    id: "V-1",
    title: "Portal staging link resolves for signed-in support agents",
    state: "claimed",
    stateLine: "Claimed pass",
    claimedOutcome: "pass",
    evidence: "https://checks.rowanfield.example/runs/rework-v1",
    outcomes: [
      {
        id: "r-1",
        pass: true,
        by: { kind: "agent", id: "lark", name: "Lark" },
        at: "Nov 24, 14:20",
        evidence: "https://checks.rowanfield.example/runs/rework-v1",
        independent: false,
      },
    ],
  },
];

const checkErrorTested: readonly Tested[] = [
  ...viewerMultiTested.slice(0, 1),
  {
    id: "V-2",
    title: "Staging portal links open for every support role",
    state: "claimed",
    stateLine: "Claimed pass",
    claimedOutcome: "pass",
    evidence: "https://checks.rowanfield.example/runs/redirect-routes",
    outcomes: [
      {
        id: "ce-1",
        pass: true,
        by: { kind: "agent", id: "harbor", name: "Harbor" },
        at: "Nov 25, 09:50",
        evidence: "https://checks.rowanfield.example/runs/redirect-routes",
        independent: false,
      },
    ],
  },
];

const compareV1EarlierVerdicts: readonly EarlierVerdict[] = [
  {
    id: "ev-1",
    who: "Elena Ortiz",
    version: 1,
    when: "Nov 24",
    words: "Elena Ortiz returned v1 · Needs evidence",
    channel: "on the web",
    reason: "Needs the live staging link.",
  },
];

export interface ServedChoiceSnapshot {
  scene: Scene;
  version: number;
  tested: readonly Tested[];
  verifiedCount?: string;
  details: NonNullable<TaskPageViewProps["details"]>;
  confidence?: TaskPageViewProps["confidence"];
  taskRecord: TaskPageViewProps["taskRecord"];
  verdictReason?: string;
  earlierVerdicts: readonly EarlierVerdict[];
  content: TaskPageViewProps["content"];
}

export function servedResultChoices(state: string) {
  if (state === "served-compare") {
    return [
      {
        key: "saved:2",
        label: "Attempt 2 · Version 2",
        version: 2,
        attempt: 2,
        kind: "saved" as const,
      },
      {
        key: "saved:1",
        label: "Version 1",
        version: 1,
        attempt: 1,
        kind: "saved" as const,
      },
    ];
  }
  if (state === "served-rework") {
    return [
      {
        key: "current",
        label: "Attempt 2 · Current",
        version: 1,
        attempt: 2,
        kind: "current" as const,
      },
      {
        key: "saved:1",
        label: "Version 1",
        version: 1,
        attempt: 1,
        kind: "saved" as const,
      },
    ];
  }
  return undefined;
}

export function servedChoiceSnapshot(
  state: string,
  choiceKey: string,
): ServedChoiceSnapshot | undefined {
  if (state === "served-compare") {
    if (choiceKey === "saved:1") {
      return {
        scene: compareV1Scene,
        version: 1,
        tested: compareV1Tested,
        verifiedCount: "0 of 1 checked",
        details: {
          next: "Replace the localhost portal URL with staging.",
          decisions: ["Kept the self-serve reset link wording."],
          deadEnds: ["Localhost URL failed remote session check."],
          notes: ["Staging portal token was pending during v1."],
        },
        confidence: {
          level: "Low confidence",
          words: "Staging redirect URL needs confirmation.",
        },
        taskRecord: { attempt: 1, started: "Nov 24", ended: "Nov 24" },
        verdictReason: "Needs the live staging link.",
        earlierVerdicts: [],
        content: {
          delivered: {
            markdown: "Initial draft by Lark with localhost URLs.",
          },
        },
      };
    }
    return {
      scene: compareV2Scene,
      version: 2,
      tested: viewerMultiTested.slice(0, 2),
      verifiedCount: "1 of 2 checked",
      details: {
        next: "Publish updated onboarding notes on Monday.",
        decisions: ["Replaced localhost URL with live staging portal address."],
        deadEnds: [],
        notes: ["Verified sidebar order against routes.json."],
      },
      confidence: {
        level: "High confidence",
        words: "All redirect URLs verified against staging.",
      },
      taskRecord: { attempt: 2, started: "Nov 25", ended: "Nov 25" },
      earlierVerdicts: compareV1EarlierVerdicts,
      content: { delivered: { markdown: reviewGuideMarkdown } },
    };
  }
  if (state === "served-rework") {
    if (choiceKey === "saved:1") {
      return {
        scene: reworkV1Scene,
        version: 1,
        tested: reworkV1Tested,
        verifiedCount: "0 of 1 checked",
        details: {
          next: "Attach staging redirect trace.",
          decisions: ["Used staging hostname from support notes."],
          deadEnds: [],
          notes: [],
        },
        confidence: {
          level: "Medium confidence",
          words: "First attempt covered basic navigation checks.",
        },
        taskRecord: { attempt: 1, started: "Nov 24", ended: "Nov 24" },
        verdictReason: "Needs the live staging link.",
        earlierVerdicts: [],
        content: {
          delivered: {
            markdown:
              "Saved Version 1 result by Lark (no live draft mixed in).",
          },
        },
      };
    }
    return {
      scene: reworkCurrentScene,
      version: 1,
      tested: reworkV1Tested,
      verifiedCount: "0 of 1 checked",
      details: {
        next: "",
        decisions: [],
        deadEnds: [],
        notes: [],
      },
      taskRecord: { attempt: 2, started: "Nov 25" },
      earlierVerdicts: compareV1EarlierVerdicts,
      content: servedContent["served-rework"] ?? {},
    };
  }
  return undefined;
}

const servedFiles: Record<string, FileRecord[]> = {
  "served-done": [doneFile],
  "served-links": [doneFile, ...doneLinks],
  "served-working": [],
  "served-failed": [failedFile],
  "served-failed-details": [failedFile],
  "served-canceled": [],
  "served-canceled-side-effects": [],
};

export function servedSample<T extends object>(
  state: string,
  sample: T,
): T & {
  layout?: "panel" | "page";
  version?: number;
  latestVersion?: number;
  attempt?: number;
  returnReason?: string;
  returnTag?: string;
  initialCheck?: string;
  initialTestedRow?: string;
  verifiedCount?: string;
  resultChoices?: readonly ResultChoice[];
} {
  if (!Object.hasOwn(servedScenes, state)) return sample;
  const tab: TabId =
    state === "served-links"
      ? "files"
      : state === "served-viewer" ||
          state === "served-viewer-panel" ||
          state === "served-empty-tested" ||
          state === "served-check-error"
        ? "tested"
        : "result";
  const isViewer = state === "served-viewer" || state === "served-viewer-panel";
  const isPanel =
    state === "served-viewer-panel" || state === "served-panel-no-reviewer";
  const compareV2 = servedChoiceSnapshot("served-compare", "saved:2");
  return {
    ...sample,
    layout: isPanel ? ("panel" as const) : ("page" as const),
    version: state === "served-compare" ? 2 : 1,
    latestVersion: state === "served-compare" ? 2 : 1,
    attempt: state === "served-compare" || state === "served-rework" ? 2 : 1,
    returnReason:
      state === "served-rework" ? "Needs the live staging link." : undefined,
    returnTag: state === "served-rework" ? "Needs evidence" : undefined,
    tab,
    initialCheck: state === "served-check-error" ? "V-2" : undefined,
    initialTestedRow: state === "served-check-error" ? "V-2" : undefined,
    canAct:
      state === "served-check-error" ||
      state === "served-rework" ||
      state === "served-compare",
    canAccept: false,
    canRequestReview: false,
    canDecideResult: false,
    canCancelTask: Boolean(servedCancels[state]),
    mode: servedCancels[state] ? ("cancel" as const) : ("ask" as const),
    chapter: servedOutlines[state]?.open,
    reviewers: [] as readonly string[],
    taskRecord:
      state === "served-compare"
        ? compareV2?.taskRecord
        : state === "served-rework"
          ? { attempt: 2, started: "Nov 25" }
          : { started: "Nov 25" },
    historyLocations: undefined,
    nextAsk: undefined,
    tested: isViewer
      ? viewerMultiTested
      : state === "served-compare"
        ? (compareV2?.tested ?? [])
        : state === "served-rework"
          ? reworkV1Tested
          : state === "served-check-error"
            ? checkErrorTested
            : [],
    verifiedCount: isViewer
      ? "1 of 4 checked"
      : state === "served-compare"
        ? compareV2?.verifiedCount
        : state === "served-rework"
          ? "0 of 1 checked"
          : state === "served-check-error"
            ? "1 of 2 checked"
            : undefined,
    earlierTested: [],
    earlierVerdicts:
      state === "served-compare" || state === "served-rework"
        ? compareV1EarlierVerdicts
        : [],
    reading: undefined,
    documents: [],
    files: servedFiles[state] ?? [],
    planSheet: "",
    fileComments: [],
    confidence: state === "served-compare" ? compareV2?.confidence : undefined,
    details:
      state === "served-compare"
        ? compareV2?.details
        : state === "served-empty-tested"
          ? { next: "", decisions: [], deadEnds: [], notes: [] }
          : undefined,
    resultChoices: servedResultChoices(state),
  };
}
