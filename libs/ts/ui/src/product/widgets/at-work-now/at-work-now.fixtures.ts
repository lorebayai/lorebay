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
  if (task.state === "Done" || task.state === "Planned") return [];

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

const reviews: readonly AtWorkNowRecord[] = [
  {
    id: "T-44",
    agent: "Quill",
    space: "crew",
    goal: "Crew pricing page",
    file: "pricing-sheet.csv",
    waitsOn: viewer.name,
    age: "3 h",
  },
  {
    id: "T-43",
    agent: "Harbor",
    space: "ops",
    goal: "Refund policy refresh",
    file: "refund-macro.md",
    waitsOn: viewer.name,
    age: "8 h",
  },
  {
    id: "T-40",
    agent: "Tide",
    space: "ops",
    goal: "Refund policy refresh",
    file: "support-macros.md",
    waitsOn: "Miles Carter",
    age: "1 d",
  },
  {
    id: "T-39",
    agent: "Quill",
    space: "crew",
    goal: "Crew pricing page",
    file: "coupon-export.csv",
    waitsOn: "Priya Nair",
    age: "1 d",
  },
  {
    id: "T-37",
    agent: "Scout",
    space: "ops",
    goal: "Vendor payments",
    file: "november-match.xlsx",
    waitsOn: "Dana Brooks",
    age: "2 d",
  },
  {
    id: "T-36",
    agent: "Harbor",
    space: "crew",
    goal: "Crew launch",
    file: "partner-call-script.md",
    waitsOn: "Miles Carter",
    age: "5 d",
  },
].map(({ id, agent, space, goal, file, waitsOn, age: when }) => ({
  id,
  state: "review",
  agent: named(agents, agent),
  space: named(spaces, space),
  goal,
  file,
  waitingOn: named(people, waitsOn),
  age: age(when),
}));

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
    id: "T-99",
    state: "working",
    space: ops,
    agent: { id: "emea", name: "Reconciliation helper for EMEA" },
    goal: "Überweisung an Müller GmbH",
    headline:
      "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?",
    age: age("1 min"),
  },
  {
    id: "T-98",
    state: "quiet",
    space: ops,
    agent: named(agents, "Quill"),
    goal: "請求書の確認",
    age: age("9 d"),
  },
] satisfies readonly AtWorkNowRecord[];
