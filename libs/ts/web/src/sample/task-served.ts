import type { TaskPageViewProps } from "../views/spaces/tasks/task-page/task-page-view";
import type { FileRecord } from "../views/spaces/tasks/task-page/files-model";
import type { HistoryChapter } from "../views/spaces/tasks/task-page/history/history";
import type { Scene } from "../views/spaces/tasks/task-page/model";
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

export const servedReleased: ReadonlySet<string> = new Set(["space_pages"]);

export const servedScenes: Record<string, Scene> = {
  "served-done": doneScene,
  "served-working": workingScene,
  "served-failed": failedScene,
  "served-canceled": canceledScene,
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

export const servedContent: Partial<
  Record<string, TaskPageViewProps["content"]>
> = {
  "served-done": {
    delivered: { markdown: doneMarkdown },
    history: doneHistory,
  },
  "served-working": {
    now: {
      result: workingMarkdown,
      drafts: [{ id: "support-macros", label: "support-macros.md" }],
    },
    history: workingHistory,
  },
  "served-failed": {
    failed: {
      failure:
        "The shared launch deck needs a password, and none was given with the task.",
    },
  },
  "served-canceled": {
    canceled: { actor: "Priya Nair", result: canceledMarkdown },
  },
};

const servedFiles: Record<string, FileRecord[]> = {
  "served-done": [doneFile],
  "served-working": [],
  "served-failed": [failedFile],
  "served-canceled": [],
};

export function servedSample<T extends object>(state: string, sample: T) {
  if (!Object.hasOwn(servedScenes, state)) return sample;
  return {
    ...sample,
    version: 1,
    tab: "result" as const,
    canAct: false,
    canAccept: false,
    canRequestReview: false,
    canDecideResult: false,
    canCancelTask: false,
    reviewers: [] as readonly string[],
    taskRecord: { started: "Nov 25" },
    historyLocations: undefined,
    nextAsk: undefined,
    tested: [],
    earlierTested: [],
    earlierVerdicts: [],
    reading: undefined,
    documents: [],
    files: servedFiles[state] ?? [],
    planSheet: "",
    fileComments: [],
    confidence: undefined,
    details: undefined,
  };
}
