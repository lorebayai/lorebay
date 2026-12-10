import { agent, world } from "@lorebay/ui/story-data";
import type {
  GoalMap,
  GoalMapAgent,
} from "../views/spaces/tasks/tasks-board/goal-map-view";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import { requiredFixture } from "./required-fixture";
import { listGoalFixtures } from "./space-goals";
import { listTaskFixtures } from "./space-tasks";

export function hasGoalMapSample(
  space: string,
  key: string | null,
): key is "G-1" | "G-301" {
  return space === "crew" && (key === "G-1" || key === "G-301");
}

function mapAgent(
  name: string,
  headline: string,
  tasks: readonly Task[],
): GoalMapAgent {
  const record = requiredFixture(agent(name), name);
  const harness = requiredFixture(
    world.harnesses.find(({ id }) => id === record.harness),
    record.harness,
  );
  return {
    id: record.id,
    name: record.name,
    harness: harness.name,
    tint: record.tint,
    headline,
    working: tasks.filter(
      ({ status }) =>
        status === "working" || status === "waiting" || status === "quiet",
    ).length,
    planned: tasks.filter(({ status }) => status === "planned").length,
    waitingOn: [],
    badges: [],
    children: [],
    delegated: [],
  };
}

export function goalMapSample(goalKey: "G-1" | "G-301"): GoalMap {
  const record = requiredFixture(
    listGoalFixtures("new-unpursued", false).find(({ key }) => key === goalKey),
    goalKey,
  );
  const goal: GoalMap["goal"] = {
    key: record.key,
    title: record.title,
    health: record.health ?? "New",
    checks: record.checks.map(({ state }) =>
      state === "claimed" ? "says" : state,
    ),
  };
  if (goalKey === "G-301") return { goal, contributors: [], unlinked: [] };

  const tasks = listTaskFixtures("default").filter(
    ({ goal }) => goal === goalKey,
  );
  const task = (key: string) =>
    requiredFixture(
      tasks.find((item) => item.key === key),
      key,
    );
  const waiting = task("T-22");
  const lark = mapAgent("Lark", "Re-running the launch macros", [task("T-65")]);
  const unlinked = task("T-67");
  return {
    goal: { ...goal, reason: record.reason },
    pursuer: {
      ...mapAgent("Harbor", "Planning the launch week", [
        task("T-43"),
        waiting,
      ]),
      waitingOn: [
        { name: world.me.name, age: requiredFixture(waiting.age, waiting.key) },
      ],
      children: [lark],
    },
    contributors: [
      mapAgent("Quill", "Ordering help center pages", [task("T-68")]),
    ],
    unlinked: [
      {
        key: unlinked.key,
        title: unlinked.title,
        agent: lark.name,
        harness: lark.harness,
        sponsor: world.me.name,
        status: unlinked.status,
      },
    ],
  };
}
