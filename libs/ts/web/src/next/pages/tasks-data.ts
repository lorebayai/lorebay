import type { z } from "zod";

import {
  listTasks,
  taskGroupNames,
  taskStates,
  type TaskSummary,
} from "../../api/tasks";
import { ageText } from "../../views/spaces/requests/request";
import type {
  Task,
  TaskGroup,
} from "../../views/spaces/tasks/tasks-list/tasks-list-model";

export type TasksSearch = Record<string, string | string[] | undefined>;
export type TasksAnswer = z.output<typeof listTasks.answer>;
type ApiGroup = (typeof taskGroupNames)[number];

export function tasksQuery(search: TasksSearch) {
  const nonempty = (value: string | string[] | undefined) =>
    typeof value === "string" && value ? value : undefined;
  const own: true | undefined = search.own === "1" ? true : undefined;
  return {
    q: nonempty(search.q),
    agent: nonempty(search.agent),
    person: nonempty(search.person),
    state: taskStates.find((state) => state === search.state),
    own,
    group: taskGroupNames.find((group) => group === search.group),
  };
}

export type TasksQuery = ReturnType<typeof tasksQuery>;

export function apiInput({ q, agent, person, state, own }: TasksQuery) {
  return {
    keyword: q,
    agent,
    person,
    state,
    own,
    limit: 20 as const,
  };
}

export function viewGroup(group: ApiGroup | null): TaskGroup {
  if (group === "waiting_on_people") return "waiting";
  if (group === "to_review") return "review";
  if (group === "failed_or_quiet") return "failed";
  return group ?? "done";
}

export function quietWords(
  task: Pick<TaskSummary, "state" | "flags">,
): string | undefined {
  if (task.state !== "working") return undefined;
  return task.flags.find((flag) => flag.kind === "quiet")?.words || undefined;
}

export function taskRow(
  summary: TaskSummary,
  spaceId: string,
  now: number,
): Task {
  const minutesSince = (at: string) =>
    Math.max(0, Math.floor((now - Date.parse(at)) / 60_000));
  const minutes = minutesSince(summary.state_changed_at);
  const age = ageText(minutes);
  const latest = summary.latest_checkpoint;
  const updatedMinutes = latest ? minutesSince(latest.at) : 0;
  const quiet = quietWords(summary);
  const waiter =
    summary.state === "waiting"
      ? summary.waiting_request?.waits_on
      : summary.review_request?.waits_on;
  return {
    id: summary.task_id,
    key: summary.key,
    title: summary.title,
    spaceId,
    group: viewGroup(summary.group),
    status: quiet ? "quiet" : summary.state,
    agent: summary.agent_name ?? summary.planner_agent_name ?? summary.person,
    sponsor: summary.person,
    waiter: waiter?.name ?? undefined,
    waiterId: waiter?.id ?? undefined,
    reason:
      quiet ??
      summary.state_reason ??
      (summary.state === "working" ? latest?.headline : undefined) ??
      "",
    checkpoint: latest
      ? {
          headline: latest.headline,
          updatedMinutes,
          updatedAge: ageText(updatedMinutes),
          elapsed: age,
        }
      : undefined,
    minutes,
    age: quiet
      ? quiet.startsWith("Quiet for ")
        ? quiet.slice("Quiet for ".length)
        : quiet
      : age,
  };
}
