import { requestKindLabel } from "@lorebay/ui/request-chip";
import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { GoalOutline, GoalReadCheck } from "../../api/goals";
import type { SceneNavigation } from "../../shell/route-navigation";
import { sceneRouteHref } from "../../shell/route-navigation";
import type {
  Ask,
  Check,
  PlanTask,
  Scene,
  ScopedThing,
} from "../../views/spaces/outlines/goal-live-view/records";
import {
  achievementRequestFor,
  plain,
  projectGoalStatus,
} from "./goal-projection";
import { age, type TaskClock } from "./task-projection";

type Header = NonNullable<GoalOutline["header"]>;
type Request = Header["requests"][number];
type TaskState = NonNullable<Header["plan"]>["items"][number]["state"];

const taskState = {
  planned: "planned",
  working: "live",
  waiting: "live",
  done: "done",
  failed: "failed",
  canceled: "canceled",
} as const satisfies Record<TaskState, PlanTask["state"]>;
const taskKind = {
  planned: "working",
  working: "working",
  waiting: "waiting",
  done: "working",
  failed: "stopped",
  canceled: "stopped",
} as const satisfies Record<TaskState, ScopedThing["kind"]>;
const requestKind: Readonly<Partial<Record<string, Ask["request"]["kind"]>>> = {
  question: "Question",
  approval: "Approval",
  knowledge: "Approval",
  result: "Review",
};
const checkState: Readonly<Record<string, Check["state"]>> = {
  passed: "passed",
  claimed_pass: "says",
  failed: "failed",
};
const periodLabel = {
  held: "web.goalPages.details.periodHeld",
  failed: "web.goalPages.details.periodFailed",
  update_missing: "web.goalPages.details.periodUpdateMissing",
} as const;

function projectCheck({
  id,
  key,
  wording,
  state,
  state_line,
  reset,
}: GoalReadCheck): Check {
  return {
    id,
    key,
    name: plain(wording),
    state: checkState[state] ?? "unchecked",
    words: state_line,
    reset: reset ?? undefined,
  };
}

function requestTitle(req: Request, fallback: string) {
  const { words } = req;
  if (!words) return fallback;
  if ("question" in words) return words.question;
  if ("action" in words) return words.action;
  if ("headline" in words) return words.headline;
  if ("ask" in words) return words.ask;
  if ("needs" in words) return words.needs;
  return fallback;
}

export function projectGoalLive(
  t: Translate,
  {
    header: { goal, plan, requests, request_links },
    chapters,
    objects,
  }: GoalOutline & { header: Header },
  context: SceneNavigation & {
    webBase: string;
    namespaceId: string;
    reader?: string;
    clock: TaskClock;
  },
  canConfirm: boolean,
): Scene {
  const { clock, reader, spaceId, namespaceId, webBase } = context;
  const fmt = formats(clock.locale, clock.timeZone);
  const date = (at: string) => fmt.date(at, clock.now);
  const route = (
    id: "goal" | "goal_live" | "space" | "request" | "task",
    key?: string,
  ) => sceneRouteHref(webBase, context, id, key);
  const goalHref = route("goal", goal.key) ?? "";
  const liveHref = route("goal_live", goal.key) ?? "";
  const ownedRequest = canConfirm
    ? achievementRequestFor(goal, reader)?.request.id
    : undefined;
  const asks: Ask[] = [];
  const otherAsks: Ask[] = [];
  for (const request of requests) {
    if (
      request.status !== "pending" ||
      !request.waits_on ||
      request.id === ownedRequest
    )
      continue;
    const requestHref = route("request", request.key ?? request.id);
    if (!requestHref) continue;
    const kind = requestKind[request.kind] ?? "Goal decision";
    const title = requestTitle(request, requestKindLabel(t, kind));
    const since = age(request.created_at, clock);
    const who = request.requester_agent_name ?? request.requested_by;
    const ask: Ask = {
      goalId: goal.id,
      id: request.id,
      who,
      age: since,
      title,
      short: title,
      line: title,
      act: "Review",
      about: [],
      waitsOn: request.waits_on.name,
      requestHref,
      request: {
        id: request.id,
        kind,
        asker: who,
        age: since,
        minutes: Math.max(
          0,
          Math.floor((clock.now - Date.parse(request.created_at)) / 60_000),
        ),
        question: title,
        target: {
          spaceId,
          section: "goals",
          title: goal.title,
          href: goalHref,
          objectKey: goal.key,
        },
      },
    };
    (request.waits_on.id === reader ? asks : otherAsks).push(ask);
  }

  const requestLink = (key: string) => ({
    href: route("request", key),
    title: key,
    line: "",
  });
  const items = plan?.items ?? [];
  const chapterRows = chapters
    .toSorted((a, b) => a.number - b.number)
    .map((row) => {
      const records = objects.filter(({ chapter }) => chapter === row.number);
      const things: ScopedThing[] = records.flatMap((entry): ScopedThing[] => {
        const base = {
          id: `${entry.kind}:${entry.id}:${entry.at}`,
          spaceId,
          date: date(entry.at),
        };
        switch (entry.kind) {
          case "request_link":
            return [{ ...base, kind: "decided", ...requestLink(entry.record) }];
          case "task": {
            const task = entry.record;
            return [
              {
                ...base,
                id: task.task_id,
                kind: taskKind[task.state],
                key: task.key,
                title: task.title,
                href: route("task", task.key),
                who: task.person,
                line:
                  task.latest_checkpoint?.headline ?? task.state_reason ?? "",
              },
            ];
          }
          case "finding": {
            const finding = entry.record;
            const check = row.checks.find(({ id }) => id === finding.check);
            return [
              {
                ...base,
                kind: "checked",
                title: check ? plain(check.wording) : finding.words,
                line: check ? finding.words : "",
                check: check?.id,
                who: finding.source.by.name,
                state: finding.verdict,
                evidence: finding.evidence?.note ?? undefined,
              },
            ];
          }
          case "request":
          case "outcome": {
            const request = entry.record;
            if ("words" in request && typeof request.words === "string") {
              return [
                {
                  ...base,
                  kind: "decided",
                  title: request.words,
                  line: "",
                  who: "by" in request ? request.by : undefined,
                },
              ];
            }
            if (!("status" in request) || entry.kind !== "outcome") return [];
            return [
              {
                ...base,
                kind: "decided",
                title: requestTitle(
                  request,
                  requestKindLabel(
                    t,
                    requestKind[request.kind] ?? "Goal decision",
                  ),
                ),
                line: "",
                href: route("request", request.key ?? request.id),
              },
            ];
          }
          case "result":
            return [
              {
                ...base,
                kind: "made",
                key: entry.record.task_key,
                title: entry.record.result.headline ?? entry.record.task_key,
                line: "",
                href: route("task", entry.record.task_key),
                who: entry.record.by,
              },
            ];
          case "round":
            return Object.entries(entry.record.decisions).map(
              ([key, decision]) => ({
                ...base,
                id: `${base.id}:${key}`,
                kind: "decided",
                title: decision.choice,
                line: "",
                who: entry.record.by,
              }),
            );
          default:
            return [];
        }
      });
      if (row.state === "live") {
        for (const key of request_links) {
          if (
            !things.some(({ href }) => href && href === route("request", key))
          )
            things.push({
              id: key,
              spaceId,
              kind: "decided",
              ...requestLink(key),
            });
        }
      }
      const period = goal.standing?.periods.find(
        (item) =>
          Date.parse(item.starts_at) === Date.parse(row.starts_at) &&
          Date.parse(item.due_at) === Date.parse(row.due_at),
      );
      return {
        id: String(row.number),
        name: row.name,
        dates: row.dates,
        things,
        href: liveHref ? `${liveHref}?at=${String(row.number)}` : undefined,
        live: row.state === "live",
        plan:
          (plan && row.state === "live") ||
          records.some(({ kind }) => kind === "plan_revision")
            ? row.plan_change
            : undefined,
        hasFailure: row.has_failure || period?.result === "failed",
        ended: period
          ? t(periodLabel[period.result])
          : row.ended_at
            ? date(row.ended_at)
            : undefined,
        spend: period?.spend,
        tasksDone: row.tasks.done,
        tasksFailed: row.tasks.failed,
        tasksOpen: row.tasks.open,
        checks: row.checks.map(projectCheck),
        notes: 0,
      };
    });
  const lastRound = objects
    .filter((row) => row.kind === "round")
    .toSorted((a, b) => b.record.number - a.record.number)[0];
  const update = goal.latest_update;
  const status = projectGoalStatus(t, goal, clock.locale, clock.timeZone);
  const endState =
    goal.state === "achieved" || goal.state === "dropped"
      ? goal.state
      : undefined;
  return {
    decisionScope: { organizationId: namespaceId, spaceId, goalId: goal.id },
    chapters: chapterRows,
    spaceId,
    id: goal.id,
    goal: goal.title,
    key: goal.key,
    tone: endState
      ? "done"
      : status.tone === "on"
        ? "ok"
        : status.tone === "risk" || status.tone === "off"
          ? "off"
          : "new",
    status: typeof status.word === "string" ? status.word : "",
    why:
      typeof status.reason === "string"
        ? status.reason
        : goal.confirmation && "not_yet" in goal.confirmation
          ? goal.confirmation.not_yet.words
          : goal.health.reason,
    agent: goal.pursuer?.agent.name ?? "",
    agentId: goal.pursuer?.agent.id,
    sponsor: goal.pursuer?.sponsor.name ?? "",
    readerId: reader ?? "",
    reader: reader === goal.owner.id ? goal.owner.name : "",
    owner: goal.owner.name,
    since: date(goal.created_at),
    due: goal.terms.deadline ? date(goal.terms.deadline) : "",
    startLabel: date(goal.created_at),
    endState,
    ended: goal.finished ? date(goal.finished.at) : undefined,
    finishDecision: goal.finished?.words,
    reported: update?.headline,
    round: lastRound && {
      number: lastRound.record.number,
      cap: plan?.round_cap ?? undefined,
      headline: lastRound.record.headline,
      age: age(lastRound.at, clock),
      nextUpdate: update?.next_update_due ? date(update.next_update_due) : "",
    },
    plan:
      (plan && {
        number: plan.number,
        reason: plan.reason,
        difference: plan.progress_words,
        done: plan.done_count,
        total: plan.total_count,
        discovered: plan.discovered_count,
        previous: plan.base || undefined,
      }) ||
      undefined,
    planTasks: items.map((item) => ({
      id: item.task_id,
      key: item.key,
      title: item.title,
      milestone: item.milestone ?? undefined,
      state: item.done ? "done" : taskState[item.state],
      who: item.for.name,
      line: item.words,
      href: route("task", item.key),
    })),
    milestones:
      plan?.milestones.map(({ key, name }) => {
        const members = items.filter(({ milestone }) => milestone === key);
        return {
          id: key,
          name,
          done: members.filter(({ done }) => done).length,
          live: members.filter(
            ({ done, state }) => !done && taskState[state] === "live",
          ).length,
          planned: members.filter(
            ({ done, state }) => !done && state === "planned",
          ).length,
          failed: members.filter(
            ({ done, state }) => !done && state === "failed",
          ).length,
        };
      }) ?? [],
    steps: items.map((item) => ({
      id: item.task_id,
      key: item.key,
      title: item.title,
      line: item.words,
      check: item.serves[0]?.id,
      links: item.serves.map(({ id }) => id),
      repairOf: item.follows_up?.task_id,
      repairDescription: item.follows_up_words ?? undefined,
    })),
    checks: goal.checks.map(projectCheck),
    more: 0,
    tasks: Object.values(goal.work.counts).reduce((sum, n) => sum + n, 0),
    asks,
    otherAsks,
    liveHref,
    goalHref,
    spaceHref: route("space") ?? "",
    pursuit: goal.pursuer ? undefined : "unassigned",
    termsVersion: goal.terms.version,
  };
}
