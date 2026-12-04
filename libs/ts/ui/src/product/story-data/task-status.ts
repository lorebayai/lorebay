import type { StatusLabelValue } from "../shared/status-label";
import type { ListTask } from "./task-list-examples";
import type { world } from "./world";

type SharedTaskState =
  ListTask["state"] | (typeof world.olderTasks)[number]["state"];
type TaskStatus = Extract<StatusLabelValue, { object: "task" | "review" }>;

const taskStatuses = {
  Planned: { object: "task", state: "planned" },
  Working: { object: "task", state: "working" },
  Waiting: { object: "task", state: "waiting" },
  Done: { object: "task", state: "done" },
  Failed: { object: "task", state: "failed" },
  Quiet: { object: "task", state: "quiet" },
  "To review": { object: "review", state: "to-review" },
  Delivered: { object: "review", state: "delivered" },
  Returned: { object: "review", state: "returned" },
} as const satisfies Record<SharedTaskState, TaskStatus>;

export function storyTaskStatus<State extends SharedTaskState>(state: State) {
  return taskStatuses[state];
}
