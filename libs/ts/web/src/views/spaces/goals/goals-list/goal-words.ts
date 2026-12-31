import type { CheckPipState } from "@lorebay/ui/check-pips";
import type { Translate } from "@lorebay/ui/messages";
import type { Tone } from "@lorebay/ui/space-list";
import type { GoalListGoal } from "./goals-list-model";
import { goalWaitsOnOther, goalWaitsOnReader } from "./goals-list-model";

export const healthKeys = {
  "Off track": "web.goalPages.words.healthOffTrack",
  "Blocked goal": "web.goalPages.words.healthBlockedGoal",
  "At risk": "web.goalPages.words.healthAtRisk",
  "Update missing": "web.goalPages.words.healthUpdateMissing",
  "On track": "web.goalPages.words.healthOnTrack",
  Proposed: "web.goalPages.words.healthProposed",
  Achieved: "web.goalPages.words.healthAchieved",
  Dropped: "web.goalPages.words.healthDropped",
} as const;

export function healthLabel(t: Translate, status: string): string {
  if (Object.hasOwn(healthKeys, status))
    return t(healthKeys[status as keyof typeof healthKeys]);
  return status;
}

export function healthTone(health?: string): Tone {
  if (health === "Off track") return "off";
  if (health === "At risk") return "risk";
  if (health === "On track" || health === "Achieved") return "good";
  return "quiet";
}

export function shortName(name: string): string {
  const trimmed = name.trim();
  if (!/^[\p{Script=Latin}\s'’.-]+$/u.test(trimmed)) return name;
  return trimmed.split(/\s+/u)[0] ?? name;
}

const periodCodes = new Map([
  ["day", "day"],
  ["week", "week"],
  ["two weeks", "two_weeks"],
  ["month", "month"],
]);

export function periodCode(period?: string) {
  if (!period) return "none";
  return periodCodes.get(period) ?? "other";
}

export function goalCadenceWord(t: Translate, period: string): string {
  return t("web.goalPages.list.cadenceWord", {
    code: periodCode(period),
    value: period,
  });
}

export function goalDaysLateWord(t: Translate, days: number): string {
  return t("web.goalPages.list.daysLate", { days });
}

export function goalPeriodsSummary(
  t: Translate,
  periods: NonNullable<GoalListGoal["periods"]>,
): string {
  const recent = periods.slice(-8);
  const held = recent.filter(({ outcome }) => outcome === "held").length;
  const failed = recent.filter(({ outcome }) => outcome === "failed").length;
  return t("web.goalPages.list.periodsSummary", {
    total: recent.length,
    held,
    hasFailed: failed > 0 ? "yes" : "no",
    failed,
  });
}

export type GoalRowWord = {
  text: string;
  tone: "attention" | "danger" | "quiet";
  dot?: boolean;
};

export function goalBarProps(goal: GoalListGoal): {
  unit: "checks" | "periods";
  states: CheckPipState[];
} {
  if (goal.period) {
    const periods = (goal.periods ?? []).slice(-8);
    return {
      unit: "periods",
      states: periods.map(({ outcome }) =>
        outcome === "held"
          ? "passed"
          : outcome === "failed"
            ? "failed"
            : "unchecked",
      ),
    };
  }
  return {
    unit: "checks",
    states: goal.checks.map(({ state }) =>
      state === "claimed" ? "says" : state,
    ),
  };
}

function healthWord(t: Translate, goal: GoalListGoal): GoalRowWord | undefined {
  switch (goal.health) {
    case "Off track":
      return { text: healthLabel(t, "Off track"), tone: "danger", dot: true };
    case "Blocked goal":
      return {
        text: t("web.goalPages.list.blocked"),
        tone: "quiet",
        dot: true,
      };
    case "At risk":
      return { text: healthLabel(t, "At risk"), tone: "quiet", dot: true };
    case "Update missing":
      return {
        text: healthLabel(t, "Update missing"),
        tone: "quiet",
        dot: true,
      };
    case "Proposed":
      return { text: healthLabel(t, "Proposed"), tone: "quiet", dot: true };
    default:
      return undefined;
  }
}

export function goalRowWords(
  t: Translate,
  goal: GoalListGoal,
  readerId: string,
  daysLate: number,
  options: { phone?: boolean; timelinePhone?: boolean } = {},
): GoalRowWord[] {
  if (goal.finished) {
    return [{ text: healthLabel(t, goal.finished), tone: "quiet", dot: false }];
  }
  const waitsOnReader = goalWaitsOnReader(goal, readerId);
  const otherWait = waitsOnReader
    ? undefined
    : goalWaitsOnOther(goal, readerId);
  const formatWaitLabel = (label: string, minutes: number, age: string) =>
    minutes > 1440 && age
      ? t("web.goalPages.list.waitingOnWithAge", { label, age })
      : label;
  const waiting: GoalRowWord | undefined = waitsOnReader
    ? {
        text: formatWaitLabel(
          t("web.goalPages.list.waitingOnYou"),
          goal.request?.minutes ?? 0,
          goal.request?.age ?? "",
        ),
        tone: "attention",
        dot: true,
      }
    : otherWait
      ? {
          text: formatWaitLabel(
            t("web.goalPages.record.waitingOn", {
              you: "no",
              name: shortName(otherWait.decider),
            }),
            otherWait.minutes,
            otherWait.age,
          ),
          tone: "quiet",
          dot: true,
        }
      : undefined;
  const health = healthWord(t, goal);

  if (options.timelinePhone) {
    if (waitsOnReader && waiting) return [waiting];
    if (daysLate > 0)
      return [
        { text: goalDaysLateWord(t, daysLate), tone: "danger", dot: false },
      ];
    if (goal.health === "Off track" && health) return [health];
    if (goal.health === "Blocked goal" && health) return [health];
    if (otherWait && waiting) return [waiting];
    if (health) return [health];
    if (goal.period)
      return [
        {
          text: goalCadenceWord(t, goal.period),
          tone: "quiet",
          dot: false,
        },
      ];
    return [];
  }

  if (options.phone) {
    if (waitsOnReader && waiting) return [waiting];
    if (goal.health === "Off track" && health) return [health];
    if (goal.health === "Blocked goal" && health) return [health];
    if (otherWait && waiting) return [waiting];
    if (health) return [health];
    return [];
  }

  const out: GoalRowWord[] = [];
  if (waiting) out.push(waiting);
  if (health && !(otherWait && goal.health === "Proposed")) {
    out.push(health);
  }
  return out;
}
