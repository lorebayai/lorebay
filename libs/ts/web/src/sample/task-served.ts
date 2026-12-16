import type { TaskPageViewProps } from "../views/spaces/tasks/task-page/task-page-view";
import type { FileRecord } from "../views/spaces/tasks/task-page/files-model";
import type { Scene } from "../views/spaces/tasks/task-page/model";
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

export const servedContent: Partial<
  Record<string, TaskPageViewProps["content"]>
> = {
  "served-done": { delivered: { markdown: doneMarkdown } },
  "served-working": {
    now: {
      result: workingMarkdown,
      drafts: [{ label: "support-macros.md" }],
    },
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

export const servedFiles: Record<string, FileRecord[]> = {
  "served-done": [doneFile],
  "served-working": [],
  "served-failed": [failedFile],
  "served-canceled": [],
};
