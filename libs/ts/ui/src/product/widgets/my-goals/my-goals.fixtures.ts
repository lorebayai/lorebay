import type { GoalStatusChecks } from "../../goals/goal-status";
import { scenarioAgents } from "../../story-data/scenario-cast";
import { scenarioGoals } from "../../story-data/work-examples";
import {
  agent,
  goalChecks,
  person,
  space,
  world,
} from "../../story-data/world";

type GoalWidgetHealth = "off" | "risk" | "on";

interface GoalWidgetGoal {
  id: string;
  name: string;
  health: GoalWidgetHealth;
  checks: GoalStatusChecks;
  deadline: { date: string; label: string };
  space?: { id: string; name: string };
  owner?: { id: string; name: string; initial: string; imageUrl?: string };
  agent?: {
    name: string;
    initial: string;
    tone?: "tint-1" | "tint-2" | "tint-3";
  };
  waitingOnViewer?: { name: string };
  reason?: string;
  history?: readonly {
    id: string;
    label: string;
    health: GoalWidgetHealth | null;
  }[];
}

const weeks = [
  "Sep 28",
  "Oct 5",
  "Oct 12",
  "Oct 19",
  "Oct 26",
  "Nov 2",
  "Nov 9",
  "Nov 16",
];

const healthByGoal: Record<string, readonly (GoalWidgetHealth | null)[]> = {
  "Crew launch": [null, null, "on", "on", "on", "risk", "risk", "off"],
  "Vendor payments": ["on", "on", "on", "on", "on", "risk", "risk", "risk"],
  "Crew pricing page": [null, null, null, "on", "on", "on", "risk", "risk"],
  "Q4 customer stories": ["on", "on", "risk", "on", "on", "on", "on", "on"],
  "Customer interview round": [
    "on",
    "on",
    "on",
    "on",
    "risk",
    "on",
    "on",
    "on",
  ],
  "Crew launch webinar": [null, null, null, null, "on", "on", "risk", "on"],
};

const tileTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function deadline(label: string) {
  const [month = "", day = ""] = label.split(" ");
  return {
    label,
    date: `2026-${month === "Nov" ? "11" : "12"}-${day.padStart(2, "0")}`,
  };
}

function fixtureSpace(id: string) {
  const record = space(id);
  return record && { id: record.id, name: record.name };
}

function fixtureAgent(name: string): NonNullable<GoalWidgetGoal["agent"]> {
  const record = agent(name);
  return {
    name,
    initial: name[0] ?? "",
    tone: record && tileTones[record.tint],
  };
}

function history(name: string): NonNullable<GoalWidgetGoal["history"]> {
  return weeks.map((week, index) => ({
    id: week,
    label: `Week of ${week}`,
    health: healthByGoal[name]?.[index] ?? null,
  }));
}

export const storyGoals: readonly GoalWidgetGoal[] = world.goals
  .filter((goal) => goal.state !== "achieved")
  .map((goal) => {
    const failure = goal.checks.find((check) => check.state === "failed");
    const hasRequest = world.requests.some(
      (request) => "goal" in request && request.goal === goal.name,
    );
    return {
      id: `${goal.space}-${goal.key}`,
      name: goal.name,
      health: goal.state,
      deadline: deadline(goal.due),
      checks: goalChecks(goal),
      space: fixtureSpace(goal.space),
      owner: person(goal.owner),
      agent: fixtureAgent(goal.agent),
      waitingOnViewer: hasRequest ? { name: world.me.name } : undefined,
      reason:
        "reason" in goal
          ? goal.reason
          : failure
            ? [`${failure.key} failed`, failure.when]
                .filter(Boolean)
                .join(" · ")
            : undefined,
      history: history(goal.name),
    };
  });

export const storyViewerId = person(world.me.name)?.id;
export const storyMyGoals = storyGoals.filter(
  ({ owner }) => owner?.id === storyViewerId,
);
export const storyWorstGoals: readonly GoalWidgetGoal[] = (
  [
    {
      id: scenarioGoals.reconciliation.id,
      name: scenarioGoals.reconciliation.title,
      owner: person(scenarioGoals.reconciliation.owner),
      space: fixtureSpace(scenarioGoals.reconciliation.spaceId),
      agent: fixtureAgent(scenarioAgents.emea.name),
      health: "off",
      deadline: deadline("Dec 31"),
      reason: "Update missing · due Nov 20",
      checks: { passed: 0, failed: 0, total: 12 },
    },
    {
      id: scenarioGoals.muller.id,
      name: scenarioGoals.muller.title,
      owner: person(scenarioGoals.muller.owner),
      space: fixtureSpace(scenarioGoals.muller.spaceId),
      agent: fixtureAgent("Scout"),
      health: "risk",
      deadline: deadline("Dec 5"),
      checks: { passed: 41, says: 58, failed: 0, total: 120 },
    },
    {
      id: scenarioGoals.invoice.id,
      name: scenarioGoals.invoice.title,
      owner: person(scenarioGoals.invoice.owner),
      space: fixtureSpace(scenarioGoals.invoice.spaceId),
      health: "on",
      deadline: deadline("Nov 22"),
      checks: { passed: 1, failed: 0, total: 1 },
    },
  ] satisfies GoalWidgetGoal[]
).map((goal) => ({ ...goal, history: history(goal.name) }));

export const storyManyGoals = [...storyWorstGoals, ...storyGoals];
