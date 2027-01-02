import type { TaskDetail, TaskResult } from "../api/tasks";
import type { TaskPageViewProps } from "../views/spaces/tasks/task-page/task-page-view";
import type { FileRecord } from "../views/spaces/tasks/task-page/files-model";
import type { HistoryChapter } from "../views/spaces/tasks/task-page/history/history";
import type {
  LiveTaskResultBinding,
  Scene,
  Tested,
} from "../views/spaces/tasks/task-page/model";
import type {
  EarlierVerdict,
  ResultChoice,
  TabId,
} from "../views/spaces/tasks/task-page/use-task";
// eslint-disable-next-line no-restricted-imports -- Story fixture runs the page's projection over sample data.
import { projectTask } from "../next/pages/task-projection";
// eslint-disable-next-line no-restricted-imports -- Story fixture runs the page's projection over sample data.
import { projectReading } from "../next/pages/task-reading";
import { englishTranslator } from "./translator";
import { formats } from "@lorebay/ui/format";
import { world } from "@lorebay/ui/story-data";
import { routePath } from "../routes";
import { scenes } from "./task-rows";

const crewSpaceName = world.spaces.find((space) => space.id === "crew")?.name;
const agentFact = (agent: string) => ({
  id: "agent",
  label: "Agent",
  value: agent,
  who: agent,
  harness: world.agents.find((entry) => entry.name === agent)?.harness,
});

const doneScene: Scene = {
  ...scenes.delivered,
  id: "T-61",
  key: "T-61",
  title: "Plan changes for the launch brief",
  why: "Finished on Nov 25",
  headline: undefined,
  facts: [
    { id: "goal", label: "Goal", value: "G-1 · Launch plan" },
    agentFact("Lark"),
  ],
};

const workingScene: Scene = {
  ...scenes.working,
  id: "T-62",
  spaceId: "crew",
  key: "T-62",
  space: "crew",
  spaceName: crewSpaceName,
  title: "Rollout notes for support",
  facts: [agentFact("Harbor")],
};

const abandonedScene: Scene = {
  ...workingScene,
  why: "Updated 5 hours ago",
};

const waitingHoldsScene: Scene = {
  ...scenes.waiting,
  word: "Waiting on Miles",
  face: "Miles Carter",
  why: "R-19 · Question · Asked 14 hours ago · 1 more request waiting",
  facts: [
    agentFact("Harbor"),
    {
      id: "wait-r-21",
      label: "Waiting on",
      value: "Priya",
      sub: "R-21 · Approval · Asked 4 hours ago",
      keepSub: true,
      who: "Priya Nair",
    },
  ],
  ask: undefined,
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
  spaceName: crewSpaceName,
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
  why: "Finished on Nov 25",
  headline: undefined,
  facts: [agentFact("Harbor")],
};

const viewerReviewScene: Scene = {
  id: "T-71",
  spaceId: "crew",
  kind: "delivered",
  status: "to review",
  word: "To review",
  tone: "wait",
  why: "Waiting on Elena · T-71 · Review · 2 h",
  key: "T-71",
  title: "Help center navigation and support schedule",
  space: "crew",
  spaceName: crewSpaceName,
  viewer: "Dana Brooks",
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
  word: "Done",
  tone: "ok",
  why: "Finished on Nov 25",
  role: "owner",
  noReviewerReason: "No one else can review here yet",
};

const compareV2Scene: Scene = {
  id: "T-73",
  spaceId: "crew",
  kind: "delivered",
  status: "to review",
  word: "To review",
  tone: "wait",
  why: "Waiting on you · 1 h ago · v2 to review",
  key: "T-73",
  title: "Onboarding guide and portal redirect",
  space: "crew",
  spaceName: crewSpaceName,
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
      id: "version",
      label: "Version",
      value: "2",
      sub: "1 returned",
      figure: "versions",
    },
    {
      id: "wait",
      label: "Waiting on",
      value: "you",
      sub: "T-73 · Review · 1 h",
      keepSub: true,
      who: "Elena Ortiz",
    },
  ],
  ask: {
    id: "ask-compare-v2",
    taskId: "T-73",
    spaceId: "crew",
    kind: "verdict",
    who: "Harbor",
    verb: "asks",
    age: "1 h",
    title: "Accept the updated onboarding links and portal redirect?",
    short: "Review v2",
    act: "Review",
    forReader: true,
    answerer: "Elena Ortiz",
    version: 2,
  },
};

const compareV1Scene: Scene = {
  ...compareV2Scene,
  ask: undefined,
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
  spaceName: crewSpaceName,
  viewer: "Elena Ortiz",
  agent: "Harbor",
  sponsor: "Elena Ortiz",
  role: "owner",
  comments: 0,
  facts: [agentFact("Harbor")],
};

const reworkV1Scene: Scene = {
  ...reworkCurrentScene,
  kind: "delivered",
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
  why: "Waiting on you · 1 h ago · to review",
  headline: "Added staging links across every onboarding note.",
  facts: [
    agentFact("Harbor"),
    {
      id: "wait",
      label: "Waiting on",
      value: "you",
      sub: "T-75 · Review · 1 h",
      keepSub: true,
      who: "Elena Ortiz",
    },
  ],
};

const verdictWaitingBase: Omit<
  Scene,
  "id" | "key" | "title" | "ask" | "facts"
> = {
  spaceId: "crew",
  kind: "delivered",
  status: "to review",
  word: "To review",
  tone: "wait",
  why: "Waiting on you · 20 m ago · ready for review",
  space: "crew",
  spaceName: crewSpaceName,
  viewer: "Elena Ortiz",
  agent: "Harbor",
  sponsor: "Miles Carter",
  role: "owner",
  headline: "Updated portal redirect table across every help center route.",
  comments: 0,
};

const declineDuplicateScene: Scene = {
  ...verdictWaitingBase,
  id: "T-76",
  key: "T-76",
  title: "Update help center redirect rules",
  facts: [
    agentFact("Harbor"),
    {
      id: "wait",
      label: "Waiting on",
      value: "you",
      sub: "R-76 · Review · 20 m",
      keepSub: true,
      who: "Elena Ortiz",
    },
  ],
  ask: {
    taskId: "T-76",
    spaceId: "crew",
    id: "R-76",
    kind: "verdict",
    version: 1,
    who: "Harbor",
    verb: "asks",
    age: "20 m",
    title: "Confirm redirect entries replace the legacy guide links",
    short: "Confirm redirect entries replace legacy links",
    act: "Review",
    answerer: "Elena Ortiz",
  },
};

const alreadyDecidedScene: Scene = {
  ...verdictWaitingBase,
  id: "T-77",
  key: "T-77",
  title: "Consolidate API token troubleshooting notes",
  facts: [
    agentFact("Harbor"),
    {
      id: "wait",
      label: "Waiting on",
      value: "you",
      sub: "R-77 · Review · 25 m",
      keepSub: true,
      who: "Elena Ortiz",
    },
  ],
  ask: {
    taskId: "T-77",
    spaceId: "crew",
    id: "R-77",
    kind: "verdict",
    version: 1,
    who: "Harbor",
    verb: "asks",
    age: "25 m",
    title: "Verify revoked-token steps cover webhook signing keys",
    short: "Verify revoked-token steps cover signing keys",
    act: "Review",
    answerer: "Elena Ortiz",
  },
};

const versionChangedSceneV1: Scene = {
  ...verdictWaitingBase,
  id: "T-78",
  key: "T-78",
  title: "Onboarding sidebar accessibility check",
  why: "Waiting on you · 1 h ago · ready for review",
  facts: [
    agentFact("Lark"),
    {
      id: "wait",
      label: "Waiting on",
      value: "you",
      sub: "R-78 · Review · 1 h",
      keepSub: true,
      who: "Elena Ortiz",
    },
  ],
  agent: "Lark",
  headline: "Initial sidebar landmark and heading order check from Lark.",
  ask: {
    taskId: "T-78",
    spaceId: "crew",
    id: "R-78",
    kind: "verdict",
    version: 1,
    who: "Lark",
    verb: "asks",
    age: "1 h",
    title: "Confirm landmark labels match the navigation audit",
    short: "Confirm landmark labels match the navigation audit",
    act: "Review",
    answerer: "Elena Ortiz",
  },
};

export const versionChangedSceneV2: Scene = {
  ...verdictWaitingBase,
  id: "T-78",
  key: "T-78",
  title: "Onboarding sidebar accessibility check",
  agent: "Harbor",
  why: "Waiting on you · 2 m ago · updated contrast ratios and focus order",
  headline: "Re-ran focus order checks and updated high-contrast tokens.",
  facts: [
    agentFact("Harbor"),
    {
      id: "wait",
      label: "Waiting on",
      value: "you",
      sub: "R-79 · Review · 2 m",
      keepSub: true,
      who: "Elena Ortiz",
    },
  ],
  ask: {
    taskId: "T-78",
    spaceId: "crew",
    id: "R-79",
    kind: "verdict",
    version: 2,
    who: "Harbor",
    verb: "asks",
    age: "2 m",
    title: "Confirm focus order and contrast fixes on Attempt 2",
    short: "Confirm focus order and contrast fixes",
    act: "Review",
    answerer: "Elena Ortiz",
  },
};

const ownPartyContributorScene: Scene = {
  ...verdictWaitingBase,
  id: "T-79",
  key: "T-79",
  title: "Update webhook retry examples",
  viewer: "Priya Nair",
  agent: "Lark",
  sponsor: "Priya Nair",
  role: "contributor",
  headline: "Added exponential backoff examples for webhook deliveries.",
  facts: [
    agentFact("Lark"),
    {
      id: "wait",
      label: "Waiting on",
      value: "you",
      sub: "R-80 · Review · 15 m",
      keepSub: true,
      who: "Priya Nair",
    },
  ],
  ask: {
    taskId: "T-79",
    spaceId: "crew",
    id: "R-80",
    kind: "verdict",
    version: 1,
    who: "Lark",
    verb: "asks",
    age: "15 m",
    title: "Verify exponential backoff timing matches API guide",
    short: "Verify backoff timing matches API guide",
    act: "Review",
    answerer: "Priya Nair",
  },
};

export const servedReleased: ReadonlySet<string> = new Set([
  "space_pages",
  "home",
  "inbox",
  "feed",
  "me_tab",
]);

const servedPassagesText =
  "# FAQ\r\n" +
  "Users: 25\r\n" +
  "Teams: 3\n" +
  "\n" +
  "## Where does phone support live?\n" +
  "Phone support moves to Fleet on Monday. Add the support handoff link to the header before owners share the page.\n" +
  "\n" +
  "## What changes for existing crews?\n" +
  "Existing crews keep their current user limit until their next renewal date. New crews start with the shared limit.\n";
const servedPassagesResult = {
  headline: "Drafted the Crew FAQ answers for review.",
  deliverables: [
    {
      id: "faq",
      key: "F-1",
      name: "T-81/faq.md",
      title: "Crew FAQ",
      kind: "markdown",
      summary: "FAQ answers on users and teams",
      role: "requested",
      agent_id: "harbor",
      agent_name: "Harbor",
      size: servedPassagesText.length,
      version: 1,
      scanned: true,
      created_at: "2026-11-25T09:20:00Z",
      completed_at: "2026-11-25T09:58:00Z",
    },
    {
      id: "chart",
      key: "F-2",
      name: "T-81/chart.png",
      title: "chart.png",
      kind: "image",
      summary: "Traction chart for the launch review",
      role: "supporting",
      agent_id: "harbor",
      agent_name: "Harbor",
      size: 48_210,
      version: 1,
      scanned: true,
      created_at: "2026-11-25T09:21:00Z",
      completed_at: "2026-11-25T09:58:00Z",
    },
  ],
  decisions: [],
  verified: [],
  open: [
    {
      kind: "note",
      text: "Keep the heading plain so the help center can match it.",
      if_happens: null,
      checkpoint: null,
      passage: {
        file: { id: "faq", key: "F-1", name: "T-81/faq.md" },
        version: 1,
        lines: { start: 1, end: 1 },
        quote: "FAQ",
      },
    },
    {
      kind: "note",
      text: "Check that 25 users is the limit before support sends this.",
      if_happens: null,
      checkpoint: null,
      passage: {
        file: { id: "faq", key: "F-1", name: "T-81/faq.md" },
        version: 1,
        lines: { start: 2, end: 2 },
        quote: "Users: 25",
      },
    },
    {
      kind: "note",
      text: "Add the support handoff link once the help center page is live.",
      if_happens: null,
      checkpoint: null,
      passage: null,
    },
  ],
  next: null,
  confidence: null,
  empty_sections: [],
} satisfies TaskResult;
const servedPassagesTask = {
  task_id: "0195e8c2-7a31-7b4e-9a55-6b7c2f3a4d10",
  key: "T-81",
  title: "Crew FAQ answers for the support handoff",
  state: "done",
  attempt: 1,
  review: "unreviewed",
  review_words: null,
  review_reason: null,
  review_revision: 0,
  state_reason: null,
  state_changed_at: "2026-11-25T10:00:00Z",
  group: "to_review",
  person: "Elena Ortiz",
  person_id: "elena",
  agent_id: "harbor",
  agent_name: "Harbor",
  holder_id: null,
  holder: null,
  planner: "Elena Ortiz",
  planner_agent_id: null,
  planner_agent_name: null,
  last_activity_at: "2026-11-25T10:00:00Z",
  review_request: {
    id: "0195e8c2-8b44-7c5f-8b66-7c8d3f4b5e21",
    key: "R-81",
    kind: "review",
    blocking: false,
    waits_on: { id: "elena", name: "Elena Ortiz" },
    asked_at: "2026-11-25T10:01:00Z",
  },
  flags: [],
  waiting_request: null,
  latest_checkpoint: null,
  waiting_requests: [],
  space: { id: "crew", slug: "crew", name: "Crew launch" },
  parent: null,
  checkpoint_count: 0,
  state_changed_by: "Harbor",
  state_changed_agent_id: "harbor",
  state_changed_agent_name: "Harbor",
  result: servedPassagesResult,
  result_version: 1,
  verdicts: [],
  return_reason: null,
  return_tag: null,
  cancel_reason: null,
  side_effects: null,
  created_at: "2026-11-25T09:10:00Z",
  started_at: "2026-11-25T09:12:00Z",
  ended_at: "2026-11-25T10:00:00Z",
  brief: null,
  blocked_by: [],
  blocks: [],
  knowledge: [],
  files: [],
} satisfies TaskDetail;
const servedPassagesReading = projectReading({
  result: servedPassagesResult,
  texts: new Map([["faq:1", servedPassagesText]]),
  agent: "Harbor",
});
const servedPassagesProps = projectTask(servedPassagesTask, {
  t: englishTranslator,
  reader: "elena",
  space: { role: "owner" },
  writable: true,
  clock: {
    locale: "en",
    now: Date.parse("2026-11-25T10:15:00Z"),
    timeZone: "UTC",
  },
  checkpoints: [],
  result: servedPassagesResult,
  placedNotes: servedPassagesReading.placed,
});

const servedHandoffText =
  "# Handoff checklist\r\n" +
  "Owners share the handoff link in the header.\r\n" +
  "Support moves to Fleet on Monday.\r\n";
const servedFilesResult = {
  headline: "Drafted the Crew FAQ and handoff checklist for review.",
  deliverables: [
    {
      id: "faq",
      key: "F-1",
      name: "T-82/faq.md",
      title: "Crew FAQ",
      kind: "markdown",
      summary: "FAQ answers on users and teams",
      role: "requested",
      agent_id: "harbor",
      agent_name: "Harbor",
      size: servedPassagesText.length,
      version: 1,
      scanned: true,
      created_at: "2026-11-25T09:20:00Z",
      completed_at: "2026-11-25T09:58:00Z",
    },
    {
      id: "handoff",
      key: "F-2",
      name: "T-82/handoff.md",
      title: "Handoff checklist",
      kind: "markdown",
      summary: "Handoff steps for owners",
      role: "requested",
      agent_id: "harbor",
      agent_name: "Harbor",
      size: servedHandoffText.length,
      version: 1,
      scanned: true,
      created_at: "2026-11-25T09:21:00Z",
      completed_at: "2026-11-25T09:58:00Z",
    },
  ],
  decisions: [],
  verified: [
    {
      key: "check-1",
      what: "Plan limits match the plan sheet",
      outcome: "pass",
      evidence: "https://checks.example.com/runs/plan-limits",
      checkpoint: null,
      state: "checked",
      state_line: "Priya Nair checked this",
      outcomes: [],
    },
    {
      key: "check-2",
      what: "Every link opens",
      outcome: "pass",
      evidence: null,
      checkpoint: null,
      state: "claimed_pass",
      state_line: "Harbor says it passes",
      outcomes: [],
    },
    {
      key: "check-3",
      what: "Reads clearly to a dispatcher",
      outcome: "not_run",
      evidence: null,
      checkpoint: null,
      state: "not_run",
      state_line: "Not checked",
      outcomes: [],
    },
  ],
  verified_count: "1 of 3 checked",
  open: [
    {
      kind: "note",
      text: "Keep the heading plain so the help center can match it.",
      if_happens: null,
      checkpoint: null,
      passage: {
        file: { id: "faq", key: "F-1", name: "T-82/faq.md" },
        version: 1,
        lines: { start: 1, end: 1 },
        quote: "FAQ",
      },
    },
    {
      kind: "note",
      text: "Use the checklist title the field team already knows.",
      if_happens: null,
      checkpoint: null,
      passage: {
        file: { id: "handoff", key: "F-2", name: "T-82/handoff.md" },
        version: 1,
        lines: { start: 1, end: 1 },
        quote: "Handoff checklist",
      },
    },
  ],
  next: null,
  confidence: null,
  empty_sections: [],
} satisfies TaskResult;
const servedFilesTask = {
  ...servedPassagesTask,
  task_id: "0195e8c2-7a31-7b4e-9a55-6b7c2f3a4d11",
  key: "T-82",
  title: "Crew FAQ and handoff checklist for the support launch",
  result: servedFilesResult,
} satisfies TaskDetail;
const servedFilesReading = projectReading({
  result: servedFilesResult,
  texts: new Map([
    ["faq:1", servedPassagesText],
    ["handoff:1", servedHandoffText],
  ]),
  agent: "Harbor",
});
const servedFilesProps = projectTask(servedFilesTask, {
  t: englishTranslator,
  reader: "elena",
  space: { role: "owner" },
  writable: true,
  clock: {
    locale: "en",
    now: Date.parse("2026-11-25T10:15:00Z"),
    timeZone: "UTC",
  },
  checkpoints: [],
  result: servedFilesResult,
  placedNotes: servedFilesReading.placed,
});

const servedCodeText =
  "export function uniqueUsers(rows: string[]): number {\n" +
  "  const seen = new Set<string>();\n" +
  "\n" +
  "  for (const row of rows) seen.add(row);\n" +
  "  return seen.size;\n" +
  "}\n";
const servedCsvText =
  "id,name,note\n" +
  '1,Ada,"first line\n' +
  "\n" +
  'second line"\n' +
  '2,Ben,"plain note"\n';
const servedPreResult = {
  headline: "Wrote the import helper and its row sheet for review.",
  deliverables: [
    {
      id: "code",
      key: "F-1",
      name: "T-83/unique-users.ts",
      title: "Unique users helper",
      kind: "code",
      summary: "Counts each person once",
      role: "requested",
      agent_id: "harbor",
      agent_name: "Harbor",
      size: servedCodeText.length,
      version: 1,
      scanned: true,
      created_at: "2026-11-25T09:20:00Z",
      completed_at: "2026-11-25T09:58:00Z",
    },
    {
      id: "rows",
      key: "F-2",
      name: "T-83/rows.csv",
      title: "Import rows",
      kind: "csv",
      summary: "Rows for the import check",
      role: "requested",
      agent_id: "harbor",
      agent_name: "Harbor",
      size: servedCsvText.length,
      version: 1,
      scanned: true,
      created_at: "2026-11-25T09:21:00Z",
      completed_at: "2026-11-25T09:58:00Z",
    },
  ],
  decisions: [],
  verified: [],
  open: [
    {
      kind: "note",
      text: "Confirm the rows loop counts each person once.",
      if_happens: null,
      checkpoint: null,
      passage: {
        file: { id: "code", key: "F-1", name: "T-83/unique-users.ts" },
        version: 1,
        lines: { start: 4, end: 4 },
        quote: "for (const row of rows) seen.add(row);",
      },
    },
    {
      kind: "note",
      text: "Confirm the quoted note keeps both lines.",
      if_happens: null,
      checkpoint: null,
      passage: {
        file: { id: "rows", key: "F-2", name: "T-83/rows.csv" },
        version: 1,
        lines: { start: 2, end: 4 },
        quote: "first line",
      },
    },
  ],
  next: null,
  confidence: null,
  empty_sections: [],
} satisfies TaskResult;
const servedPreTask = {
  ...servedPassagesTask,
  task_id: "0195e8c2-7a31-7b4e-9a55-6b7c2f3a4d14",
  key: "T-83",
  title: "Unique users helper and import rows for the launch",
  result: servedPreResult,
} satisfies TaskDetail;
const servedPreReading = projectReading({
  result: servedPreResult,
  texts: new Map([
    ["code:1", servedCodeText],
    ["rows:1", servedCsvText],
  ]),
  agent: "Harbor",
});
const servedPreProps = projectTask(servedPreTask, {
  t: englishTranslator,
  reader: "elena",
  space: { role: "owner" },
  writable: true,
  clock: {
    locale: "en",
    now: Date.parse("2026-11-25T10:15:00Z"),
    timeZone: "UTC",
  },
  checkpoints: [],
  result: servedPreResult,
  placedNotes: servedPreReading.placed,
});

const servedJsonText =
  "[\n" +
  "  {\n" +
  '    "plan": "Crew",\n' +
  '    "users": 25,\n' +
  '    "teams": 3,\n' +
  '    "handoff": "https://lorebay.example.com/crew/support-handoff?source=faq&plan=crew"\n' +
  "  },\n" +
  "\n" +
  "  {\n" +
  '    "plan": "Team",\n' +
  '    "users": 10,\n' +
  '    "teams": 2,\n' +
  '    "handoff": "https://lorebay.example.com/team/support-handoff?source=faq&plan=team"\n' +
  "  }\n" +
  "]\n";
const servedJsonResult = {
  headline: "Confirmed the plan usage numbers for review.",
  deliverables: [
    {
      id: "plans",
      key: "F-1",
      name: "T-84/plan-usage.json",
      title: "Plan usage",
      kind: "json",
      summary: "Plan usage numbers and handoff links",
      role: "requested",
      agent_id: "harbor",
      agent_name: "Harbor",
      size: servedJsonText.length,
      version: 1,
      scanned: true,
      created_at: "2026-11-25T09:20:00Z",
      completed_at: "2026-11-25T09:58:00Z",
    },
  ],
  decisions: [],
  verified: [],
  open: [
    {
      kind: "note",
      text: "Confirm the Crew limit before this goes to support.",
      if_happens: null,
      checkpoint: null,
      passage: {
        file: { id: "plans", key: "F-1", name: "T-84/plan-usage.json" },
        version: 1,
        lines: { start: 3, end: 6 },
        quote: '"plan": "Crew",',
      },
    },
    {
      kind: "note",
      text: "Check the Team limit against the plan sheet.",
      if_happens: null,
      checkpoint: null,
      passage: {
        file: { id: "plans", key: "F-1", name: "T-84/plan-usage.json" },
        version: 1,
        lines: { start: 10, end: 13 },
        quote: '"plan": "Team",',
      },
    },
  ],
  next: null,
  confidence: null,
  empty_sections: [],
} satisfies TaskResult;
const servedJsonTask = {
  ...servedPassagesTask,
  task_id: "0195e8c2-7a31-7b4e-9a55-6b7c2f3a4d15",
  key: "T-84",
  title: "Confirm plan usage numbers for the support handoff",
  result: servedJsonResult,
} satisfies TaskDetail;
const servedJsonReading = projectReading({
  result: servedJsonResult,
  texts: new Map([["plans:1", servedJsonText]]),
  agent: "Harbor",
});
const servedJsonProps = projectTask(servedJsonTask, {
  t: englishTranslator,
  reader: "elena",
  space: { role: "owner" },
  writable: true,
  clock: {
    locale: "en",
    now: Date.parse("2026-11-25T10:15:00Z"),
    timeZone: "UTC",
  },
  checkpoints: [],
  result: servedJsonResult,
  placedNotes: servedJsonReading.placed,
});

export const servedScenes: Record<string, Scene> = {
  "served-done": doneScene,
  "served-links": doneScene,
  "served-working": workingScene,
  "served-waiting-holds": waitingHoldsScene,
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
  "served-cancel-refused": abandonedScene,
  "served-viewer": viewerReviewScene,
  "served-viewer-panel": viewerReviewScene,
  "served-panel-no-reviewer": panelNoReviewerScene,
  "served-empty-tested": rolloutDoneScene,
  "served-compare": compareV2Scene,
  "served-rework": reworkCurrentScene,
  "served-check-error": checkErrorScene,
  "served-decline-duplicate": declineDuplicateScene,
  "served-already-decided": alreadyDecidedScene,
  "served-version-changed": versionChangedSceneV1,
  "served-own-party-contributor": ownPartyContributorScene,
  "served-passages": servedPassagesProps.scene,
  "served-passages-two-files": servedFilesProps.scene,
  "served-passages-pre": servedPreProps.scene,
  "served-passages-json": servedJsonProps.scene,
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

const accessibilityCheckV1Markdown = `## Onboarding sidebar checks

First pass on sidebar links and keyboard navigation.

- Contrast: raised link text against the tinted sidebar surface
- Focus order: moving tab stop order from header into space links`;

const accessibilityCheckV2Markdown = `## Onboarding sidebar accessibility check

Updated contrast ratios and focus order for the onboarding sidebar.

- Contrast: all sidebar items and status badges now clear 4.5:1
- Focus order: tab order follows landmark hierarchy from switcher to tasks
- Visible focus: keyboard rings stay clear on links, controls, and menus`;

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
    when: `Nov 25, ${formats("en").clockTime(when)}`,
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
      when: `${day}, ${formats("en").clockTime(time)}`,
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

type ServedCancel = { error?: string; refused?: boolean };

export const servedCancels: Partial<Record<string, readonly ServedCancel[]>> = {
  "served-cancel-pending": [],
  "served-cancel-refused": [
    {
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
  "served-waiting-holds": { now: { headline: "Drafting the Fleet email" } },
  "served-checkpoints": { delivered: { markdown: doneMarkdown } },
  "served-more": rolloutSoFar,
  "served-more-loading": rolloutSoFar,
  "served-more-failed": { delivered: { markdown: rolloutMarkdown } },
  "served-many": rolloutSoFar,
  "served-cancel-pending": rolloutSoFar,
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
          when: "Nov 25, 11:05 AM",
          headline: "Opened staging token environment",
        },
        {
          number: 2,
          when: "Nov 25, 11:18 AM",
          headline: "Re-running staging redirect smoke tests",
          state: "live",
        },
      ],
    },
  },
  "served-check-error": { delivered: { markdown: reviewGuideMarkdown } },
  "served-decline-duplicate": { delivered: { markdown: reviewGuideMarkdown } },
  "served-already-decided": { delivered: { markdown: reviewGuideMarkdown } },
  "served-version-changed": {
    delivered: { markdown: accessibilityCheckV1Markdown },
  },
  "served-own-party-contributor": {
    delivered: { markdown: reviewGuideMarkdown },
  },
};

const viewerMultiTested: readonly Tested[] = [
  {
    id: "V-1",
    title: "Sidebar navigation order matches help center index",
    state: "passed",
    stateLine: "Miles Carter checked this",
    claimedOutcome: "pass",
    claimedBy: "Harbor",
    who: "Miles Carter",
    when: "Nov 25, 10:15 AM",
    evidence: "https://checks.rowanfield.example/runs/help-navigation",
    outcomes: [
      {
        id: "o-2",
        pass: true,
        by: { kind: "person", id: "miles", name: "Miles Carter" },
        at: "Nov 25, 10:15 AM",
        note: "Confirmed against routes.json on staging.",
        independent: true,
      },
    ],
  },
  {
    id: "V-2",
    title: "Long verification report resolves for all onboarding pages",
    state: "claimed",
    stateLine: "Harbor says it passes",
    claimedOutcome: "pass",
    claimedBy: "Harbor",
    who: "Harbor",
    evidence:
      "https://checks.rowanfield.example/builds/onboarding-verification-2026-11-25/reports/help-navigation-and-redirects/long-verification-run-report-output.html",
    outcomes: [],
  },
  {
    id: "V-3",
    title: "Live production webhook smoke test after deploy",
    state: "unchecked",
    stateLine: "not run",
    claimedOutcome: "not_run",
    outcomes: [],
  },
  {
    id: "V-4",
    title: "Support hours banner matches weekday schedule",
    state: "failed",
    stateLine: "failure reported by Priya Nair",
    claimedOutcome: "fail",
    claimedBy: "Harbor",
    who: "Priya Nair",
    when: "Nov 25, 10:22 AM",
    outcomes: [
      {
        id: "o-5",
        pass: false,
        by: { kind: "person", id: "priya", name: "Priya Nair" },
        at: "Nov 25, 10:22 AM",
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
    stateLine: "failure reported by Elena Ortiz",
    claimedOutcome: "pass",
    claimedBy: "Lark",
    who: "Elena Ortiz",
    when: "Nov 24, 4:02 PM",
    evidence: "https://checks.rowanfield.example/runs/v1-redirect",
    outcomes: [
      {
        id: "c-2",
        pass: false,
        by: { kind: "person", id: "elena", name: "Elena Ortiz" },
        at: "Nov 24, 4:02 PM",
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
    stateLine: "Lark says it passes",
    claimedOutcome: "pass",
    claimedBy: "Lark",
    who: "Lark",
    evidence: "https://checks.rowanfield.example/runs/rework-v1",
    outcomes: [],
  },
];

const checkErrorTested: readonly Tested[] = [
  ...viewerMultiTested.slice(0, 1),
  {
    id: "V-2",
    title: "Staging portal links open for every support role",
    state: "claimed",
    stateLine: "Harbor says it passes",
    claimedOutcome: "pass",
    claimedBy: "Harbor",
    who: "Harbor",
    evidence: "https://checks.rowanfield.example/runs/redirect-routes",
    outcomes: [],
  },
];

const compareV1EarlierVerdicts: readonly EarlierVerdict[] = [
  {
    id: "ev-1",
    review: "changes_requested",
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
        review: "to review",
        date: "Nov 25",
      },
      {
        key: "saved:1",
        label: "Version 1",
        version: 1,
        attempt: 1,
        kind: "saved" as const,
        review: "returned",
        date: "Nov 24",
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
        review: "returned",
        date: "Nov 24",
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
  if (state === "served-version-changed" && choiceKey === "saved:2") {
    return {
      scene: versionChangedSceneV2,
      version: 2,
      tested: viewerMultiTested.slice(0, 2),
      verifiedCount: "1 of 2 checked",
      details: {
        next: "Publish updated sidebar accessibility guide.",
        decisions: ["Re-ran keyboard navigation order check across tabs."],
        deadEnds: [],
        notes: [],
      },
      taskRecord: { attempt: 2, started: "Nov 25", ended: "Nov 25" },
      earlierVerdicts: [],
      content: { delivered: { markdown: accessibilityCheckV2Markdown } },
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
  "served-waiting-holds": [],
};

export function servedSample<T extends object>(
  state: string,
  sample: T,
): T & {
  layout?: "panel" | "page";
  version?: number;
  latestVersion?: number;
  returnReason?: string;
  returnTag?: string;
  initialCheck?: string;
  initialTested?: boolean;
  initialTestedRow?: string;
  verifiedCount?: string;
  canRequestReview?: boolean;
  canDecideResult?: boolean;
  resultChoices?: readonly ResultChoice[];
  liveResult?: LiveTaskResultBinding;
  acceptanceAuthority?: string;
} {
  if (!Object.hasOwn(servedScenes, state)) return sample;
  if (
    state === "served-passages" ||
    state === "served-passages-two-files" ||
    state === "served-passages-pre" ||
    state === "served-passages-json"
  ) {
    const props =
      state === "served-passages"
        ? servedPassagesProps
        : state === "served-passages-two-files"
          ? servedFilesProps
          : state === "served-passages-pre"
            ? servedPreProps
            : servedJsonProps;
    const reading =
      state === "served-passages"
        ? servedPassagesReading
        : state === "served-passages-two-files"
          ? servedFilesReading
          : state === "served-passages-pre"
            ? servedPreReading
            : servedJsonReading;
    return {
      ...sample,
      ...props,
      layout: "page" as const,
      version: 1,
      latestVersion: 1,
      tab: "result" as const,
      initialDetails: false,
      initialTested: false,
      initialCheck: undefined,
      initialTestedRow: undefined,
      canAct: true,
      canRequestReview: false,
      canCancelTask: false,
      reviewers: [] as readonly string[],
      mode: "ask" as const,
      chapter: undefined,
      historyLocations: undefined,
      nextAsk: undefined,
      earlierTested: [],
      fileComments: [],
      planSheet: "",
      documents: reading.documents,
      reading: reading.reading,
      resultChoices: undefined,
    };
  }
  const tab: TabId = state === "served-links" ? "files" : "result";
  const testedOpen =
    state === "served-viewer" ||
    state === "served-viewer-panel" ||
    state === "served-empty-tested" ||
    state === "served-check-error";
  const isViewer = state === "served-viewer" || state === "served-viewer-panel";
  const isPanel =
    state === "served-viewer-panel" || state === "served-panel-no-reviewer";
  const isVerdictStory =
    state === "served-compare" ||
    state === "served-decline-duplicate" ||
    state === "served-already-decided" ||
    state === "served-version-changed" ||
    state === "served-own-party-contributor";
  const mayDecide =
    isVerdictStory ||
    state === "served-empty-tested" ||
    state === "served-panel-no-reviewer";
  const compareV2 = servedChoiceSnapshot("served-compare", "saved:2");
  const sceneForState = servedScenes[state];
  return {
    ...sample,
    layout: isPanel ? ("panel" as const) : ("page" as const),
    version: state === "served-compare" ? 2 : 1,
    latestVersion: state === "served-compare" ? 2 : 1,
    returnReason:
      state === "served-rework" ? "Needs the live staging link." : undefined,
    returnTag: state === "served-rework" ? "Needs evidence" : undefined,
    tab,
    initialCheck: state === "served-check-error" ? "V-2" : undefined,
    initialTested: testedOpen || undefined,
    initialTestedRow: state === "served-check-error" ? "V-2" : undefined,
    canAct:
      state === "served-check-error" ||
      state === "served-rework" ||
      state === "served-compare" ||
      mayDecide,
    canAccept: mayDecide && state !== "served-own-party-contributor",
    canAnswer: isVerdictStory,
    canRequestReview: false,
    canDecideResult: mayDecide,
    nameVerdictVersion: isVerdictStory ? true : undefined,
    acceptanceAuthority:
      state === "served-own-party-contributor"
        ? "An owner or admin of Crew launch may accept it."
        : undefined,
    liveResult:
      mayDecide && sceneForState
        ? {
            spaceId: sceneForState.spaceId,
            taskId: sceneForState.id,
            version: 1,
            reviewRevision: 0,
          }
        : undefined,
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
            : isVerdictStory
              ? viewerMultiTested.slice(0, 2)
              : [],
    verifiedCount: isViewer
      ? "1 of 4 checked"
      : state === "served-compare"
        ? compareV2?.verifiedCount
        : state === "served-rework"
          ? "0 of 1 checked"
          : state === "served-check-error" || isVerdictStory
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
