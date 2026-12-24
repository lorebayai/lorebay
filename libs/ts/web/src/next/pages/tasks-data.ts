import { agentNameForReader } from "@lorebay/ui/agent-name";
import type { Translate } from "@lorebay/ui/messages";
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

function ageAt(t: Translate, at: string | undefined, now: number) {
  if (!at) return { minutes: undefined, age: undefined };
  const parsed = Date.parse(at);
  if (!Number.isFinite(parsed)) return { minutes: undefined, age: undefined };
  const minutes = Math.max(0, Math.floor((now - parsed) / 60_000));
  return { minutes, age: ageText(t, minutes) };
}

function blockedWords({ flags }: Pick<TaskSummary, "flags">) {
  return flags.find((flag) => flag.kind === "blocked")?.words;
}

function reviewRowFields(
  t: Translate,
  summary: TaskSummary,
  group: TaskGroup,
  now: number,
  stateTiming: { minutes: number | undefined; age: string | undefined },
): Pick<
  Task,
  | "status"
  | "waiter"
  | "waiterId"
  | "reason"
  | "reviewReason"
  | "minutes"
  | "age"
> {
  if (group === "review") {
    const request = summary.review_request;
    const timing = ageAt(t, request?.asked_at, now);
    return {
      status: "to review",
      waiter: request?.waits_on?.name ?? undefined,
      waiterId: request?.waits_on?.id ?? undefined,
      reason: summary.review_words ?? summary.state_reason ?? "",
      ...timing,
    };
  }
  if (group === "returned") {
    return {
      status: "returned",
      reviewReason: summary.review_reason ?? undefined,
      reason: summary.review_reason ?? summary.state_reason ?? "",
    };
  }
  if (group === "done") {
    const status =
      summary.review === "accepted"
        ? "accepted"
        : summary.review === "declined"
          ? "declined"
          : summary.state;
    return {
      status,
      reason:
        summary.state_reason ??
        (summary.review === "declined" ? summary.review_reason : undefined) ??
        "",
      ...stateTiming,
    };
  }
  const waiter =
    summary.state === "waiting"
      ? summary.waiting_request?.waits_on
      : summary.review_request?.waits_on;
  const latest = summary.latest_checkpoint;
  const quiet = quietWords(summary);
  return {
    status: quiet ? "quiet" : summary.state,
    waiter: waiter?.name ?? undefined,
    waiterId: waiter?.id ?? undefined,
    reason:
      (summary.state === "planned" ? blockedWords(summary) : undefined) ??
      quiet ??
      summary.state_reason ??
      (summary.state === "working" ? latest?.headline : undefined) ??
      "",
    minutes: stateTiming.minutes,
    age: quiet
      ? quiet.startsWith("Quiet for ")
        ? quiet.slice("Quiet for ".length)
        : quiet
      : stateTiming.age,
  };
}

function rowAgent(
  t: Translate,
  summary: TaskSummary,
  readerId?: string,
): Pick<Task, "agent" | "agentInfo"> {
  const isHolder = summary.agent_name !== null;
  const bare = isHolder ? summary.agent_name : summary.planner_agent_name;
  const vendor = isHolder ? summary.agent_vendor : summary.planner_agent_vendor;
  const sponsor = isHolder
    ? (summary.agent_sponsor ?? {
        id: summary.person_id,
        name: summary.person,
      })
    : (summary.planner_agent_sponsor ??
      (summary.planner ? { name: summary.planner } : undefined));
  const agent = bare
    ? agentNameForReader(
        t,
        bare,
        sponsor,
        readerId ? { id: readerId } : undefined,
      )
    : summary.person;
  return {
    agent,
    agentInfo: {
      harness: bare === null ? undefined : vendor?.name,
      letter: bare ? Array.from(bare.trim())[0] : undefined,
    },
  };
}

export function taskRow(
  t: Translate,
  summary: TaskSummary,
  spaceId: string,
  now: number,
  readerId?: string,
): Task {
  const group = viewGroup(summary.group);
  const latest = summary.latest_checkpoint;
  const updated = ageAt(t, latest?.at, now);
  const stateTiming = ageAt(t, summary.state_changed_at, now);
  const fields = reviewRowFields(t, summary, group, now, stateTiming);
  const elapsed = fields.status === "quiet" ? stateTiming.age : fields.age;
  return {
    id: summary.task_id,
    key: summary.key,
    title: summary.title,
    spaceId,
    group,
    ...rowAgent(t, summary, readerId),
    sponsor: summary.person,
    parentId: summary.parent?.task_id,
    version: summary.attempt,
    blocker: blockedWords(summary),
    ...fields,
    checkpoint: latest
      ? {
          headline: latest.headline,
          updatedMinutes: updated.minutes ?? 0,
          updatedAge: updated.age ?? "",
          elapsed: elapsed ?? "",
        }
      : undefined,
  };
}
