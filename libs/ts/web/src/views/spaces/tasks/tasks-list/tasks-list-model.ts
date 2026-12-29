import type { Translate } from "@lorebay/ui/messages";
import type {
  FileKind,
  FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";

import type { Ask } from "../task-page/model";

export const groupNames = {
  waiting: "Waiting on people",
  review: "To review",
  failed: "Failed or quiet",
  returned: "Returned",
  working: "Working",
  planned: "Planned",
  done: "Done",
  canceled: "Canceled",
} as const;

export type TaskGroup = keyof typeof groupNames;
export type TaskStatus =
  | "waiting"
  | "to review"
  | "failed"
  | "quiet"
  | "returned"
  | "working"
  | "planned"
  | "delivered"
  | "accepted"
  | "declined"
  | "done"
  | "canceled";

export const order = Object.keys(groupNames) as TaskGroup[];

export function groupLabel(t: Translate, group: TaskGroup) {
  return t("web.tasks.groups.name", { group });
}
export type TaskResultBinding = {
  spaceId: string;
  taskId: string;
  taskKey: string;
  version: number;
};

export type Task = {
  id: string;
  recordId?: string;
  spaceId: string;
  key: string;
  title: string;
  reason: string;
  agent: string;
  agentId?: string;
  personId?: string;
  sponsor: string;
  sponsorId?: string;
  sponsorFormer?: boolean;
  group: TaskGroup;
  status: TaskStatus;
  goal?: string;
  goalId?: string;
  href?: string;
  agentInfo?: { harness?: string; tint?: 1 | 2 | 3; bareName?: string };
  mayReview?: boolean;
  mayAccept?: boolean;
  goalLabel?: string;
  checkpoint?: {
    headline: string;
    updatedMinutes: number;
    updatedAge: string;
    elapsed: string;
  };
  cover?: FileThumbnailPreview | null;
  facts?: readonly { label: string; value: string }[];
  waiter?: string;
  waiterId?: string;
  ask?: string;
  requests?: readonly Ask[];
  age?: string;
  minutes?: number;
  result?: string;
  deliveredOn?: string;
  titleParts?: readonly { text: string; lang?: string }[];
  steps?: string;
  burst?: boolean;
  origin?: "planned" | "started";
  incomplete?: boolean;
  reviewTag?: string;
  passedOn?: string;
  requestAssignment?: string;
  version?: number;
  reviewActor?: string;
  reviewReason?: string;
  canceledBy?: string;
  canceledReason?: string;
  canceledAt?: number;
  blocker?: string;
  quietFlag?: string | null;
  sponsorQuestion?: string;
  ownAgentAcceptance?: boolean;
  /** A finished result the reader hasn't opened, kept in view with Done. */
  unopened?: boolean;
  /** Finished before the days Done keeps a task. */
  pastDone?: boolean;
  /** The task this one was planned under. */
  parentId?: string;
};

/** How folded away a group is, from rows shown to hidden; To review shows only its first two. */
const folding: Record<TaskGroup, number> = {
  waiting: 0,
  failed: 0,
  returned: 0,
  working: 0,
  review: 1,
  planned: 2,
  done: 3,
  canceled: 4,
};

// A sub-task that needs a person stays in its own group, as does a result nobody has opened.
const staysInGroup = new Set<TaskGroup>([
  "waiting",
  "review",
  "failed",
  "returned",
]);

/** The rows to draw under each parent, keyed by the parent's ID. */
export function subtaskRows(tasks: readonly Task[]) {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  const under = new Map<string, Task[]>();
  for (const task of tasks) {
    const parent = task.parentId ? byId.get(task.parentId) : undefined;
    if (!parent || task.unopened || staysInGroup.has(task.group)) continue;
    // Never hide a row inside a group that is folded further than its own.
    if (folding[parent.group] > folding[task.group]) continue;
    under.set(parent.id, [...(under.get(parent.id) ?? []), task]);
  }
  return under;
}

export function resultKind(
  file?: string,
): Extract<FileKind, "sheet" | "deck" | "document"> {
  if (file?.endsWith(".xlsx")) return "sheet";
  if (file?.endsWith(".pptx")) return "deck";
  return "document";
}

export function taskActorKey(task: Task): string {
  if (task.agentId) return `agent:${task.agentId}`;
  if (task.personId) return `person:${task.personId}`;
  return task.agent;
}
