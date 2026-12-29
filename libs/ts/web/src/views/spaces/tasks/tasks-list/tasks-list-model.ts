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
  /** Server-assigned five-group classification when read from the web task list endpoint. */
  displayGroup?: TaskDisplayGroup;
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
  waitingRequestKind?: string;
  lastActivityAt?: string;
  lastActivityMinutes?: number;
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

export const displayGroupOrder = [
  "waiting_on_you",
  "needs_a_look",
  "working",
  "planned",
  "done",
] as const;

export type TaskDisplayGroup = (typeof displayGroupOrder)[number];

export const WAIT_AGE_MIN_MINUTES = 1440;

export function taskActorKey(task: Task): string {
  if (task.agentId) return `agent:${task.agentId}`;
  if (task.personId) return `person:${task.personId}`;
  return task.agent;
}

export function isTaskBlocked(task: Pick<Task, "blocker">): boolean {
  return Boolean(task.blocker);
}

export function isTaskWaitingOnReader(
  task: Pick<Task, "group" | "status" | "waiterId" | "mayReview">,
  readerId?: string,
): boolean {
  if (task.group === "waiting" || task.status === "waiting") {
    return Boolean(task.waiterId && readerId && task.waiterId === readerId);
  }
  if (task.group === "review" || task.status === "to review") {
    return Boolean(
      task.mayReview ||
      (task.waiterId && readerId && task.waiterId === readerId),
    );
  }
  return false;
}

/** Maps a task into one of the five approved display groups. */
export function taskDisplayGroup(
  task: Task,
  readerId?: string,
): TaskDisplayGroup {
  if (task.group === "done" || task.group === "canceled" || task.unopened) {
    return "done";
  }
  if (isTaskWaitingOnReader(task, readerId)) {
    return "waiting_on_you";
  }
  if (
    task.group === "failed" ||
    task.group === "returned" ||
    task.group === "waiting" ||
    task.group === "review" ||
    task.status === "failed" ||
    task.status === "quiet" ||
    task.status === "returned" ||
    isTaskBlocked(task)
  ) {
    return "needs_a_look";
  }
  if (task.group === "planned" || task.status === "planned") {
    return "planned";
  }
  return "working";
}

function needsLookRank(task: Task): number {
  if (task.status === "failed") return 0;
  if (isTaskBlocked(task)) return 1;
  if (task.status === "quiet") return 2;
  if (task.status === "returned" || task.group === "returned") return 3;
  return 4;
}

export type TaskDisplaySort = "longest_wait" | "newest" | "oldest";

export function sortTasksInDisplayGroup(
  tasks: readonly Task[],
  group: TaskDisplayGroup,
  sort: TaskDisplaySort,
  compare: (a: string, b: string) => number,
): Task[] {
  const copy = [...tasks];
  copy.sort((a, b) => {
    if (group === "done" && Boolean(a.unopened) !== Boolean(b.unopened)) {
      return a.unopened ? -1 : 1;
    }
    if (group === "needs_a_look") {
      const aFail = a.status === "failed" ? 0 : 1;
      const bFail = b.status === "failed" ? 0 : 1;
      if (aFail !== bFail) return aFail - bFail;
      if (sort === "longest_wait") {
        const rankDiff = needsLookRank(a) - needsLookRank(b);
        if (rankDiff !== 0) return rankDiff;
      }
    }
    const aMin =
      typeof a.minutes === "number" && Number.isFinite(a.minutes)
        ? a.minutes
        : undefined;
    const bMin =
      typeof b.minutes === "number" && Number.isFinite(b.minutes)
        ? b.minutes
        : undefined;
    if (sort === "newest") {
      if (aMin !== undefined && bMin !== undefined && aMin !== bMin) {
        return aMin - bMin;
      }
    } else if (aMin !== undefined && bMin !== undefined && aMin !== bMin) {
      // Both longest_wait and oldest place older items (higher minutes) first.
      return bMin - aMin;
    }
    return compare(a.title, b.title);
  });
  return copy;
}
