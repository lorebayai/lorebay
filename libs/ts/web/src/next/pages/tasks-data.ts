import { agentName } from "../../agent-name";
import type { z } from "zod";

import type { Translate } from "@lorebay/ui/messages";
import { formats } from "@lorebay/ui/format";
import {
  listTasks,
  taskGroupNames,
  taskStates,
  type TaskSummary,
} from "../../api/tasks";
import { defaultWebSettings } from "../../web-settings";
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
    goal: nonempty(search.goal),
    state: taskStates.find((state) => state === search.state),
    own,
    group: taskGroupNames.find((group) => group === search.group),
  };
}

export type TasksQuery = ReturnType<typeof tasksQuery>;

export function apiInput(
  { q, agent, person, goal, state, own }: TasksQuery,
  rows: number = defaultWebSettings.lists.rows,
) {
  return {
    keyword: q,
    agent,
    person,
    goal,
    state,
    own,
    limit: rows,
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

export function isQuietTask({
  state,
  flags,
}: Pick<TaskSummary, "state" | "flags">) {
  return state === "working" && flags.some(({ kind }) => kind === "quiet");
}

function ageAt(locale: string, at: string | undefined, now: number) {
  if (!at) return { minutes: undefined, age: undefined };
  const parsed = Date.parse(at);
  if (!Number.isFinite(parsed)) return { minutes: undefined, age: undefined };
  const minutes = Math.max(0, Math.floor((now - parsed) / 60_000));
  return { minutes, age: formats(locale).age(minutes) };
}

function blockedWords({ flags }: Pick<TaskSummary, "flags">) {
  return flags.find((flag) => flag.kind === "blocked")?.words;
}

function reviewRowFields(
  locale: string,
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
  | "quietFlag"
> & { waitingRequestKind?: string } {
  if (group === "review") {
    const request = summary.review_request;
    const timing = ageAt(locale, request?.asked_at, now);
    return {
      status: "to review",
      waiter: request?.waits_on?.name ?? undefined,
      waiterId: request?.waits_on?.id ?? undefined,
      waitingRequestKind: "result",
      reason: summary.review_words ?? summary.state_reason ?? "",
      ...timing,
    };
  }
  if (group === "returned") {
    return {
      status: "returned",
      reviewReason: summary.review_reason ?? undefined,
      reason: summary.review_reason ?? summary.state_reason ?? "",
      ...stateTiming,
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
  const waitingRequestKind =
    summary.state === "waiting" ? summary.waiting_request?.kind : undefined;
  const requestTiming =
    summary.state === "waiting" && summary.waiting_request?.asked_at
      ? ageAt(locale, summary.waiting_request.asked_at, now)
      : stateTiming;
  const latest = summary.latest_checkpoint;
  const quiet = isQuietTask(summary);
  const quietFlag = quietWords(summary);
  return {
    status: quiet ? "quiet" : summary.state,
    waiter: waiter?.name ?? undefined,
    waiterId: waiter?.id ?? undefined,
    waitingRequestKind,
    quietFlag: quiet ? (quietFlag ?? null) : undefined,
    reason:
      (summary.state === "planned" ? blockedWords(summary) : undefined) ??
      quietFlag ??
      summary.state_reason ??
      (summary.state === "working" ? latest?.headline : undefined) ??
      "",
    minutes: requestTiming.minutes,
    age: quietFlag ? undefined : requestTiming.age,
  };
}

export function taskOwnerSponsor(
  task: { person_id: string; person_former?: boolean },
  sponsor: { id: string; name: string; former?: boolean } | null | undefined,
) {
  return sponsor && sponsor.id === task.person_id && task.person_former
    ? { ...sponsor, former: true }
    : sponsor;
}

export function taskAgent(task: TaskSummary) {
  const planned =
    task.planner_agent_name !== null &&
    (task.state === "planned" || task.agent_name === null);
  return planned
    ? {
        id: task.planner_agent_id,
        name: task.planner_agent_name,
        harness: task.planner_agent_vendor?.name,
        sponsor: task.planner_agent_sponsor,
      }
    : {
        id: task.agent_id,
        name: task.agent_name,
        harness: task.agent_vendor?.name,
        sponsor: task.agent_sponsor,
      };
}

export function taskRow(
  locale: string,
  summary: TaskSummary,
  spaceId: string,
  now: number,
  t: Translate,
  reader?: string,
): Task {
  const { id, name, harness, sponsor } = taskAgent(summary);
  const group = viewGroup(summary.group);
  const latest = summary.latest_checkpoint;
  const updated = ageAt(locale, latest?.at, now);
  const lastActivity = ageAt(locale, summary.last_activity_at, now);
  const stateTiming = ageAt(locale, summary.state_changed_at, now);
  const fields = reviewRowFields(locale, summary, group, now, stateTiming);
  const elapsed = fields.status === "quiet" ? stateTiming.age : fields.age;
  return {
    id: summary.task_id,
    key: summary.key,
    title: summary.title,
    spaceId,
    group,
    agent: name ? agentName(t, name, sponsor, reader) : summary.person,
    agentId: name ? (id ?? undefined) : undefined,
    personId: name ? undefined : summary.person_id,
    agentInfo: name ? { harness, bareName: name } : undefined,
    sponsor: summary.person,
    parentId: summary.parent?.task_id,
    goal: summary.goal?.id,
    goalId: summary.goal?.id,
    goalLabel: summary.goal?.title,
    lastActivityAt: summary.last_activity_at,
    lastActivityMinutes: lastActivity.minutes,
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
