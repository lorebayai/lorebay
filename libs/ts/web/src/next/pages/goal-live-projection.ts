import { requestKindLabel } from "@lorebay/ui/request-chip";
import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { GoalOutline, GoalReadCheck } from "../../api/goals";
import type { SceneNavigation } from "../../shell/route-navigation";
import { sceneRouteHref } from "../../shell/route-navigation";
import type {
  Ask,
  Check,
  GoalChapterEvent,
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
const requestKind: Readonly<Partial<Record<string, Ask["request"]["kind"]>>> = {
  question: "Question",
  approval: "Approval",
  knowledge: "Approval",
  result: "Review",
};
const kindFor = (kind: string) => requestKind[kind] ?? "Goal decision";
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

function latestRound(records: GoalOutline["objects"]) {
  return records
    .filter((record) => record.kind === "round")
    .toSorted((a, b) => b.record.number - a.record.number)[0];
}

function evidenceOf(finding: GoalReadCheck["findings"][number] | undefined) {
  const file = finding?.evidence?.file;
  const link = finding?.evidence?.link;
  const href = link ?? (file?.removed ? undefined : file?.short_link);
  return href && finding
    ? { href, name: link ?? file?.name ?? href, source: finding.source.by.name }
    : undefined;
}

function projectCheck(check: GoalReadCheck): Check {
  const setter = check.findings.find(({ id }) => id === check.state_finding);
  return {
    id: check.id,
    key: check.key,
    name: plain(check.wording),
    state: checkState[check.state] ?? "unchecked",
    words: check.state_line,
    reset: check.reset ?? undefined,
    evidence: evidenceOf(setter),
    claimedBy:
      check.state === "claimed_pass" ? setter?.source.by.name : undefined,
    decidedBy: check.decider?.in_place?.by.name ?? check.decider?.name,
  };
}

function requestTitle(t: Translate, req: Request) {
  const { words } = req;
  const fallback = requestKindLabel(t, kindFor(req.kind));
  if (!words) return fallback;
  if ("question" in words) return words.question;
  if ("action" in words) return words.action;
  if ("headline" in words) return words.headline;
  if ("ask" in words) return words.ask;
  if ("needs" in words) return words.needs;
  if ("checks" in words) return t("web.goalPages.waiting.isThisGoalAchieved");
  if ("proposals" in words) {
    const [proposal] = words.proposals;
    const title =
      proposal &&
      ("title" in proposal ? proposal.title : proposal.difference[0]);
    return req.target?.title || title || fallback;
  }
  return fallback;
}

export function projectGoalLive(
  t: Translate,
  {
    header: { goal, plan, requests },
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
    const kind = kindFor(request.kind);
    const title = requestTitle(t, request);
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
      about: request.task ? [request.task.task_id] : [],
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

  const items = plan?.items ?? [];
  const planIds = new Set(items.map(({ task_id }) => task_id));
  const planTasks: PlanTask[] = items.map((item) => ({
    id: item.task_id,
    key: item.key,
    title: item.title,
    milestone: item.milestone ?? undefined,
    state: item.done
      ? "done"
      : item.state === "working" || item.state === "waiting"
        ? "live"
        : item.state,
    href: route("task", item.key),
  }));
  const chapterRows = chapters
    .toSorted((a, b) => a.number - b.number)
    .map((row) => {
      const records = objects.filter(({ chapter }) => chapter === row.number);
      const events: GoalChapterEvent[] = [];
      const things: ScopedThing[] = records.flatMap((entry): ScopedThing[] => {
        const base = {
          id: `${entry.kind}:${entry.id}:${entry.at}`,
          spaceId,
          date: date(entry.at),
        };
        switch (entry.kind) {
          case "event":
          case "update":
          case "round": {
            const record = entry.record;
            const history = "words" in record;
            const name = history
              ? record.words
              : "report" in record
                ? record.report.headline
                : record.headline;
            if (name)
              events.push({
                name,
                line: "",
                who: history ? "" : record.by,
                date: base.date,
                key: history ? `${record.kind}:${entry.id}` : entry.id,
                revision: 0,
                kind: entry.kind === "event" ? "history" : entry.kind,
              });
            if (entry.kind !== "round") return [];
            return Object.entries(entry.record.decisions).map(
              ([key, decision]) => ({
                ...base,
                id: `${base.id}:${key}`,
                kind: "decided",
                title: decision.choice,
                line: decision.reason ?? "",
                who: entry.record.by,
                byAgent: true,
              }),
            );
          }
          case "task": {
            const task = entry.record;
            if (task.state !== "working" && task.state !== "waiting") return [];
            return [
              {
                ...base,
                id: task.task_id,
                kind: task.state,
                key: task.key,
                title: task.title,
                href: route("task", task.key),
                who: task.person,
                requestId: task.waiting_request?.id,
                outside: Boolean(plan && !planIds.has(task.task_id)),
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
                id: base.id,
                spaceId,
                kind: "checked",
                title: check ? plain(check.wording) : finding.words,
                line: check ? finding.words : "",
                check: check?.id,
                state:
                  finding.verdict === "failed"
                    ? "failed"
                    : finding.independent &&
                        finding.sets_state &&
                        finding.evidence
                      ? "passed"
                      : "says",
                href: evidenceOf(finding)?.href,
                evidence:
                  finding.evidence?.note ??
                  finding.evidence?.file?.removed ??
                  undefined,
              },
            ];
          }
          case "outcome": {
            const request = entry.record;
            return [
              {
                ...base,
                kind: "decided",
                title: requestTitle(t, request),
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
                byAgent: true,
              },
            ];
          default:
            return [];
        }
      });
      const period = goal.standing?.periods.find(
        (item) =>
          Date.parse(item.starts_at) === Date.parse(row.starts_at) &&
          Date.parse(item.due_at) === Date.parse(row.due_at),
      );
      return {
        id: String(row.number),
        name: row.name,
        dates: row.dates,
        by: latestRound(records)?.record.by,
        things,
        events,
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
        spend:
          period?.spend ??
          ((goal.kind === "finite" || row.state === "live") && row.spend.length
            ? fmt.list(
                row.spend.map(({ amount, unit }) =>
                  unit.toLowerCase() === "usd"
                    ? fmt.money(amount, { maximumSignificantDigits: 15 })
                    : `${fmt.number(amount, { maximumSignificantDigits: 15 })} \u2068${unit}\u2069`,
                ),
                "dot",
              )
            : undefined),
        tasksDone: row.tasks.done,
        tasksFailed: row.tasks.failed,
        tasksOpen: row.tasks.open,
        checks: row.checks.map(projectCheck),
        notes: 0,
      };
    });
  const lastRound = latestRound(objects);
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
    planTasks,
    milestones:
      plan?.milestones.map(({ key: id, name }) => {
        const counts = { done: 0, live: 0, planned: 0, failed: 0 };
        for (const { milestone, state } of planTasks)
          if (milestone === id && state !== "canceled") counts[state]++;
        return { id, name, ...counts };
      }) ?? [],
    steps: items
      .filter(({ done, state }) => !done && state === "planned")
      .map((item) => ({
        id: item.task_id,
        key: item.key,
        title: item.title,
        line: item.brief ?? "",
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
