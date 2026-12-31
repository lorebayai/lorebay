import {
  Activity,
  Bot,
  Coins,
  Flag,
  Hourglass,
  Image,
  Newspaper,
  Pin,
  Radio,
  Target,
  Undo2,
  Users,
} from "lucide-react";
import type {
  AtWorkNowAgent,
  AtWorkNowDay,
  AtWorkNowPresence,
  AtWorkNowRecord,
} from "@lorebay/ui/at-work-now";
import type { PageWidget } from "@lorebay/ui/widget-grid";
import type { DeadlineRecord } from "@lorebay/ui/deadlines";
import type { ReturnedAndFailedRecord } from "@lorebay/ui/returned-and-failed";
import { person, world } from "@lorebay/ui/story-data";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import { failedHistory } from "./task-history";
import { cards } from "./spaces-shared";
import { supportMacrosHeadline } from "./task-rows";
import type { TaskResultHistory } from "./space-tasks";
import type { FailedGoalCheck } from "./goal-findings";

export const widgets = {
  goals: ["Goals", "Outcomes", "The goals that need a look first.", Target],
  waiting: [
    "Waiting on people",
    "Attention",
    "Open requests by the person who can answer.",
    Users,
  ],
  agents: [
    "At work now",
    "Agents",
    "What this space’s agents are working on.",
    Bot,
  ],
  live: ["Live now", "Agents", "Work you can watch as it happens.", Radio],
  results: [
    "Latest results",
    "Outcomes",
    "What this space has delivered.",
    Image,
  ],
  returned: [
    "Returned and failed",
    "Outcomes",
    "Work that needs another try.",
    Undo2,
  ],
  spend: [
    "Agent spend",
    "Agents",
    "What agents reported spending on this space’s goals.",
    Coins,
  ],
  deadlines: [
    "Deadlines",
    "Attention",
    "Goal and request deadlines in the next four weeks.",
    Hourglass,
  ],
  changes: [
    "Since you looked",
    "Catch-up",
    "Changes you have yet to see in this space.",
    Activity,
  ],
  feed: ["Feed", "Catch-up", "The newest changes in this space.", Newspaper],
  knowledge: [
    "Knowledge health",
    "Knowledge",
    "Flags that need a look in this space’s Knowledge.",
    Flag,
  ],
  pinned: [
    "Pinned",
    "Shortcuts",
    "Places the leads want this space to find.",
    Pin,
  ],
} as const;

export type WidgetKey = keyof typeof widgets;
export const widget = (
  key: WidgetKey,
  size: PageWidget["size"],
): PageWidget => ({ id: key, kind: key, size });
export const gallery = Object.entries(widgets).map(
  ([kind, [title, group, description]]) => ({
    kind,
    title,
    group,
    description,
  }),
);

export const templates = [
  {
    id: "balanced",
    name: "Balanced",
    job: "For a space with any purpose",
    items: [
      widget("goals", "M"),
      widget("waiting", "M"),
      widget("agents", "M"),
      widget("results", "S"),
    ],
  },
  {
    id: "goal-push",
    name: "Goal push",
    job: "Drive finite goals to deadlines",
    items: [
      widget("goals", "L"),
      widget("waiting", "M"),
      widget("changes", "S"),
      widget("deadlines", "M"),
      widget("spend", "S"),
      widget("results", "L"),
    ],
  },
  {
    id: "operations",
    name: "Operations",
    job: "Run standing goals",
    items: [
      widget("agents", "L"),
      widget("goals", "M"),
      widget("returned", "S"),
      widget("spend", "M"),
      widget("results", "S"),
    ],
  },
  {
    id: "knowledge-hub",
    name: "Knowledge hub",
    job: "Curate guidance people rely on",
    items: [
      widget("knowledge", "L"),
      widget("waiting", "M"),
      widget("feed", "S"),
      widget("pinned", "M"),
      widget("results", "S"),
    ],
  },
];

export const arranged = [
  widget("goals", "M"),
  widget("waiting", "M"),
  widget("agents", "M"),
  widget("results", "M"),
  widget("knowledge", "M"),
  widget("feed", "M"),
];

export const names = [
  "Coordination internationale des équipes de lancement et d’assistance",
  "Подготовка запуска для международной поддержки и выездных команд",
  "Kundendienstvereinbarungsdokumentationsfreigabe",
  "إطلاق خدمة الجدولة وإدارة عمليات الدعم الميداني للعملاء",
];

export type Goal = {
  title: string;
  owner: string;
  status: string;
  detail: string;
  due?: string;
  pips: string[];
};
export const goals: Goal[] = [
  {
    title: "Crew launch",
    owner: "Elena Ortiz",
    status: "Off track",
    detail: "A check failed Nov 20",
    due: "2026-12-10",
    pips: ["failed", "claimed", "unchecked"],
  },
  {
    title: "Crew pricing page",
    owner: "Miles Carter",
    status: "At risk",
    detail: "Review requested Nov 24",
    due: "2026-12-16",
    pips: ["passed", "passed", "claimed", "unchecked", "unchecked"],
  },
  {
    title: "Crew launch webinar",
    owner: "Miles Carter",
    status: "On track",
    detail: "Speakers confirmed Nov 12",
    due: "2026-12-20",
    pips: ["passed", "passed", "claimed"],
  },
];
export const overviewDay = "2026-11-25";

const overviewCutoff = Date.parse(overviewDay + "T12:00:00Z");
const minutesPerDay = 24 * 60;
const periodMinutes = 30 * minutesPerDay;
const workStates: Partial<Record<Task["status"], AtWorkNowRecord["state"]>> = {
  waiting: "waiting",
  working: "working",
  "to review": "review",
  failed: "failed",
  quiet: "quiet",
};

function taskMinutes({ minutes, age }: Task) {
  if (minutes != null) return minutes;
  if (!age) return undefined;
  const elapsed = /^(\d+(?:\.\d+)?) (min|h|d)$/u.exec(age);
  if (!elapsed) return undefined;
  const [, amount, unit] = elapsed;
  return (
    Number(amount) * (unit === "d" ? minutesPerDay : unit === "h" ? 60 : 1)
  );
}

function failureAge(task: Task) {
  const ended = Math.max(
    ...taskFailures(task)
      .map(({ at }) => Date.parse(at))
      .filter((time) => time <= overviewCutoff),
  );
  if (!Number.isFinite(ended)) return;
  const minutes = Math.floor((overviewCutoff - ended) / 60_000);
  const days = Math.floor(minutes / minutesPerDay);
  const hours = Math.floor(minutes / 60);
  return {
    minutes,
    label: days
      ? `${String(days)} d`
      : hours
        ? `${String(hours)} h`
        : `${String(minutes)} min`,
  };
}

export function overviewWork(
  space: { id: string; name: string },
  tasks: readonly Task[],
  agents: readonly AtWorkNowAgent[],
  firstJoin?: { agentId: string; age: { label: string; minutes: number } },
) {
  const records = tasks.flatMap<AtWorkNowRecord>((task) => {
    const state = workStates[task.status];
    const identity = agents.find(({ name }) => name === task.agent);
    const minutes = taskMinutes(task);
    if (
      !state ||
      !identity ||
      (state === "review" && minutes != null && minutes >= periodMinutes)
    )
      return [];
    const sponsor = person(task.sponsor);
    const waiting = world.waitingOnOthers.find(
      (request) =>
        "task" in request &&
        request.task === task.key &&
        request.space === space.id,
    );
    const waitingOn = person(task.waiter ?? waiting?.who ?? "");
    const common = {
      id: task.key,
      space,
      agent: { ...identity, sponsor: sponsor ?? identity.sponsor },
      goal: task.goalLabel,
      age: (state === "failed" && !task.age && failureAge(task)) || {
        minutes: minutes ?? Number.POSITIVE_INFINITY,
        label: task.age ?? "",
      },
      headline:
        task.checkpoint?.headline ??
        (space.id === "ops" && task.key === "T-46"
          ? supportMacrosHeadline
          : task.reason),
    };
    if (state === "review")
      return task.result
        ? [{ ...common, state, file: task.result, waitingOn }]
        : [];
    if (state === "waiting" || state === "working")
      return [{ ...common, state, waitingOn }];
    return [{ ...common, state }];
  });
  const activeAgents = new Set(records.map(({ agent }) => agent.id));
  const assignedAgents = new Set(tasks.map(({ agent }) => agent));
  const presence = agents.flatMap<AtWorkNowPresence>((agent) => {
    if (activeAgents.has(agent.id)) return [];
    return firstJoin?.agentId === agent.id &&
      firstJoin.age.minutes < minutesPerDay &&
      !assignedAgents.has(agent.name)
      ? [{ agent, space, state: "joined", age: firstJoin.age }]
      : [{ agent, space, state: "idle" }];
  });
  return { records, presence };
}

const dayLabel = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});

export function overviewWorkHistory(spaceId: string, tasks: readonly Task[]) {
  const days = Array.from({ length: 14 }, (_, index): AtWorkNowDay => {
    const day = new Date(`${overviewDay}T00:00:00Z`);
    day.setUTCDate(day.getUTCDate() - index);
    return {
      spaceId,
      date: day.toISOString().slice(0, 10),
      label: dayLabel.format(day),
      done: 0,
      failed: 0,
      canceled: 0,
    };
  });
  const daysByDate = new Map(days.map((day) => [day.date, day]));
  let recorded = false;
  for (const task of tasks) {
    const failures = taskFailures(task);
    for (const { at } of failures) {
      const ended = new Date(at);
      if (!Number.isFinite(ended.getTime())) continue;
      const day = daysByDate.get(ended.toISOString().slice(0, 10));
      if (!day) continue;
      day.failed++;
      recorded = true;
    }
    const age = taskMinutes(task);
    const day = age == null ? undefined : days[Math.floor(age / minutesPerDay)];
    if (!day) continue;
    if (task.status === "failed" && !failures.length) day.failed++;
    else if (task.status === "canceled") day.canceled++;
    else if (["done", "review", "returned"].includes(task.group)) day.done++;
    else continue;
    recorded = true;
  }
  return recorded ? days : [];
}

type OutcomeKinds = NonNullable<ReturnedAndFailedRecord["currentKinds"]>;
const emptyOutcome = (): OutcomeKinds => ({
  checksFailed: 0,
  resultsReturned: 0,
  resultsDeclined: 0,
  tasksFailed: 0,
});

const taskFailureEvents = [
  ...cards.flatMap(({ at, href, changes }) =>
    at
      ? changes.flatMap(({ kind, status, quote }) =>
          kind === "Results" && status === "Failed"
            ? [{ href, at, reason: quote }]
            : [],
        )
      : [],
  ),
  ...failedHistory.flatMap(({ path, dateTime, records }) =>
    path && dateTime
      ? records.flatMap(({ id, words }) =>
          id === "failure"
            ? [
                {
                  href: path.split("/live")[0] ?? path,
                  at: dateTime,
                  reason: words,
                },
              ]
            : [],
        )
      : [],
  ),
];
const datedTaskFailures = [
  ...new Map(
    taskFailureEvents.map((event) => [
      `${event.href}:${String(Date.parse(event.at))}`,
      event,
    ]),
  ).values(),
];

function taskFailures(task: Task) {
  return datedTaskFailures.filter(({ href }) => href === task.href);
}

export function overviewOutcomes(
  spaceId: string,
  tasks: readonly Task[],
  goals: readonly { key: string; title: string }[],
  checkedGoals: readonly GoalListGoal[],
  failedChecks: readonly FailedGoalCheck[],
  history: TaskResultHistory | undefined,
) {
  const counts = new Map<
    string | undefined,
    {
      currentKinds: OutcomeKinds;
      previousKinds: OutcomeKinds;
    }
  >();
  const reasons = new Map<string | undefined, string[]>();
  function record(
    goal: string | undefined,
    at: string,
    kind: keyof OutcomeKinds,
    reason?: string,
  ) {
    const minutes = (overviewCutoff - Date.parse(at)) / 60_000;
    if (
      !Number.isFinite(minutes) ||
      minutes < 0 ||
      minutes >= 2 * periodMinutes
    )
      return;
    const row = counts.get(goal) ?? {
      currentKinds: emptyOutcome(),
      previousKinds: emptyOutcome(),
    };
    const window =
      minutes < periodMinutes ? row.currentKinds : row.previousKinds;
    window[kind]++;
    counts.set(goal, row);
    if (reason && minutes < periodMinutes)
      reasons.set(goal, [...(reasons.get(goal) ?? []), reason]);
  }
  const goalNames = new Map(goals.map(({ key, title }) => [key, title]));
  const seenChecks = new Set<string>();
  for (const goal of checkedGoals) {
    for (const check of goal.checks) {
      if (check.state !== "failed" || !check.observedOn) continue;
      const identity = `${goal.key}:${check.id}:${check.observedOn}`;
      if (seenChecks.has(identity)) continue;
      seenChecks.add(identity);
      const at = /^\d{4}-/u.test(check.observedOn)
        ? check.observedOn
        : `${check.observedOn} ${overviewDay.slice(0, 4)} UTC`;
      record(goal.key, at, "checksFailed", check.title);
    }
  }
  for (const { goal, at, title } of failedChecks)
    record(goal, at, "checksFailed", title);
  for (const task of tasks) {
    for (const failure of taskFailures(task))
      record(task.goal, failure.at, "tasksFailed", failure.reason);
    const versions = task.href ? history?.[task.href] : undefined;
    for (const result of Object.values(versions ?? {})) {
      const decision = result?.decision;
      if (decision?.verdict === "changes" || decision?.verdict === "declined")
        record(
          task.goal,
          decision.at,
          decision.verdict === "changes"
            ? "resultsReturned"
            : "resultsDeclined",
          decision.reason,
        );
      for (const prior of result?.priorVerdicts ?? []) {
        if (
          prior.at &&
          (prior.verdict === "changes" || prior.verdict === "declined")
        )
          record(
            task.goal,
            prior.at,
            prior.verdict === "changes" ? "resultsReturned" : "resultsDeclined",
            prior.words,
          );
      }
    }
  }
  const total = (kinds: OutcomeKinds) =>
    kinds.checksFailed +
    kinds.resultsReturned +
    kinds.resultsDeclined +
    kinds.tasksFailed;
  const orderedKeys = [
    ...new Set([...goalNames.keys(), ...counts.keys()]),
  ].filter((key) => key !== undefined);
  return [...orderedKeys, undefined].flatMap<ReturnedAndFailedRecord>((key) => {
    const kinds = counts.get(key);
    if (!kinds) return [];
    return [
      {
        ...kinds,
        id: key ?? "unfiled",
        spaceId,
        goal: key ? goalNames.get(key) : undefined,
        current: total(kinds.currentKinds),
        previous: total(kinds.previousKinds),
        reasons: reasons.get(key),
      },
    ];
  });
}

const goalStates: Readonly<Partial<Record<string, string>>> = {
  "Off track": "off",
  "Blocked goal": "blocked",
  "At risk": "risk",
  "Update missing": "missing",
  "On track": "on",
  Proposed: "proposed",
};

export function overviewGoalState(health?: string) {
  return (health && goalStates[health]) || "noagent";
}

export function overviewDeadlines(
  goals: readonly GoalListGoal[],
  spaceId: string,
): DeadlineRecord[] {
  return goals.flatMap((goal) => {
    if (goal.finished || !goal.due) return [];
    const date = new Date(
      /^\d{4}-\d{2}-\d{2}$/u.test(goal.due)
        ? goal.due
        : `${goal.due} ${overviewDay.slice(0, 4)} UTC`,
    );
    if (!Number.isFinite(date.getTime())) return [];
    const due = date.toISOString().slice(0, 10);
    if (due < overviewDay || due > "2026-12-23") return [];
    return [
      {
        id: goal.key,
        spaceId,
        kind: "goal",
        title: goal.title,
        due,
        owner: { kind: "person", name: goal.owner },
        health:
          goal.health === "Off track"
            ? "off"
            : goal.health === "At risk"
              ? "risk"
              : "on",
        healthLabel: goal.health ?? "On track",
      },
    ];
  });
}
