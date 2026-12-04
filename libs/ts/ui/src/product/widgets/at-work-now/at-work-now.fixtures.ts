import {
  reconciliationQuestion,
  reconciliationWork,
} from "../../story-data/work-examples";
import { storyLatestResults } from "../latest-results/latest-results.fixtures";
import { world } from "../../story-data/world";
import type {
  AtWorkNowAgent,
  AtWorkNowPresence,
  AtWorkNowProps,
  AtWorkNowRecord,
} from "./at-work-now";
import type { AtWorkNowDay } from "./tasks-ended";

const people = new Map(world.people.map((person) => [person.name, person]));
const spaces = new Map(world.spaces.map((space) => [space.id, space]));
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const agents = new Map(
  world.agents.map(
    ({ id, name, harness, sponsor, tint }) =>
      [
        name,
        {
          id,
          name,
          harness,
          sponsor: people.get(sponsor),
          tone: tones[tint],
        },
      ] satisfies [string, AtWorkNowAgent],
  ),
);

function named<K, V>(map: ReadonlyMap<K, V>, key: K): V {
  const record = map.get(key);
  if (!record)
    throw new Error(
      "The live activity example requires a sample record for each reference.",
    );
  return record;
}

const { id: viewerId, name: viewerName } = named(people, world.me.name);
const viewer = { id: viewerId, name: viewerName };
const ops = named(spaces, "research");

const ageUnit = { min: 1, h: 60, d: 1440 } as const;
function age(label: string) {
  const [value, unit] = label.split(" ");
  return {
    label,
    minutes: Number(value) * ageUnit[unit as keyof typeof ageUnit],
  };
}

const tasks = world.tasks.flatMap<AtWorkNowRecord>((task) => {
  if (
    task.state === "Done" ||
    task.state === "Planned" ||
    task.state === "To review" ||
    task.state === "Delivered"
  )
    return [];

  const record = {
    id: task.key,
    space: named(spaces, task.space),
    agent: named(agents, task.agent),
    goal:
      "goal" in task
        ? task.goal
        : task.key === "T-29"
          ? "Crew launch"
          : undefined,
    age: age(task.age),
  };
  if (task.state === "Quiet") return [{ ...record, state: "quiet" }];
  if (task.state === "Failed") {
    return [{ ...record, state: "failed", headline: task.now }];
  }
  if (task.state === "Waiting") {
    const request = world.waitingOnOthers.find(
      (item) => "task" in item && item.task === task.key,
    );
    return [
      {
        ...record,
        state: "waiting",
        headline: request?.q,
        waitingOn: request && people.get(request.who),
      },
    ];
  }
  const waitingOn = world.requests.some(
    (item) => "task" in item && item.task === task.key,
  );
  return [
    {
      ...record,
      state: "working",
      headline: task.now,
      waitingOn: waitingOn ? viewer : undefined,
    },
  ];
});

const reviewTasks = new Set(["T-44", "T-43", "T-40", "T-39", "T-37", "T-36"]);
const reviews: readonly AtWorkNowRecord[] = storyLatestResults.flatMap(
  (result) =>
    result.waitsOn && reviewTasks.has(result.taskKey)
      ? [
          {
            id: result.id,
            state: "review",
            agent: named(agents, result.agent.name),
            space: result.space,
            goal: result.goal,
            file: result.file.name,
            waitingOn: result.waitsOn,
            age: age(result.age),
          },
        ]
      : [],
);

const days: readonly AtWorkNowDay[] = [
  [1, 0, 0],
  [3, 0, 0],
  [4, 0, 0],
  [2, 0, 0],
  [5, 1, 0],
  [3, 0, 0],
  [1, 0, 0],
  [0, 0, 0],
  [4, 0, 1],
  [5, 0, 0],
  [6, 0, 0],
  [3, 0, 0],
  [4, 1, 0],
  [1, 0, 0],
].map(([done = 0, failed = 0, canceled = 0], index) => ({
  spaceId: ops.id,
  date: `2026-11-${String(index + 8).padStart(2, "0")}`,
  label: `Nov ${String(index + 8)}`,
  done,
  failed,
  canceled,
}));

export const storyAtWorkNowInput = {
  records: [...tasks, ...reviews],
  days,
  viewer,
} satisfies Pick<AtWorkNowProps, "records" | "days" | "viewer">;

export const storyAtWorkNowJoin = [
  {
    agent: named(agents, "Harbor"),
    space: ops,
    state: "joined",
    age: age("2 min"),
  },
] satisfies readonly AtWorkNowPresence[];

export const storyAtWorkNowIdle = [
  { agent: named(agents, "Harbor"), space: ops, state: "idle" },
  { agent: named(agents, "Tide"), space: ops, state: "idle" },
] satisfies readonly AtWorkNowPresence[];

export const storyAtWorkNowWorstCase = [
  {
    id: reconciliationWork.activity.id,
    state: "working",
    space: named(spaces, reconciliationWork.activity.spaceId),
    agent: reconciliationWork.activity.agent,
    goal: reconciliationWork.activity.goal,
    headline: reconciliationQuestion,
    age: age("1 min"),
  },
  {
    id: reconciliationWork.quiet.id,
    state: "quiet",
    space: named(spaces, reconciliationWork.quiet.spaceId),
    agent: named(agents, reconciliationWork.quiet.agent),
    goal: reconciliationWork.quiet.goal,
    age: age("9 d"),
  },
] satisfies readonly AtWorkNowRecord[];
