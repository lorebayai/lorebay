import {
  reconciliationRequest,
  scenarioCloseBatches,
  weeklyClose,
  scenarioGoals,
} from "../../story-data/work-examples";
import { agent, person, world } from "../../story-data/world";
import type {
  DeadlinePerson,
  DeadlineRecord,
  DeadlinesProps,
} from "./deadlines";

const today = "2026-11-21";

function personOwner(name: string): DeadlinePerson {
  return { kind: "person", name, initial: person(name)?.initial };
}

const dueDays: Readonly<Record<string, string>> = {
  "Nov 27": "2026-11-27",
  "Nov 30": "2026-11-30",
  "Dec 1": "2026-12-01",
  "Dec 5": "2026-12-05",
  "Dec 10": "2026-12-10",
  "Dec 12": "2026-12-12",
  "Dec 8": "2026-12-08",
};
const starts: Readonly<Record<string, string>> = {
  "Crew launch": "2026-10-12",
  "Crew pricing page": "2026-10-19",
  "Crew launch webinar": "2026-10-26",
};
const goalHealth = { on: "On track", risk: "At risk", off: "Off track" };

const goals = world.goals.flatMap((goal): DeadlineRecord[] => {
  if (goal.state === "achieved") return [];
  const due = dueDays[goal.due];
  return due
    ? [
        {
          id: goal.key,
          kind: "goal",
          title: goal.name,
          spaceId: goal.space,
          start: starts[goal.name] ?? "2026-09-21",
          due,
          health: goal.state,
          healthLabel: goalHealth[goal.state],
          owner: personOwner(goal.owner),
        },
      ]
    : [];
});

const request = world.requests.find(({ id }) => id === "r2");
if (!request)
  throw new Error("The deadlines example requires a request with a due time.");

const refund = {
  id: request.id,
  kind: "request",
  title: request.q,
  spaceId: request.space,
  due: today,
  time: "17:00",
  asker: {
    kind: "agent",
    name: request.agent,
    tone: agent(request.agent)?.tint === 3 ? "tint-3" : "tint-1",
  },
  recipient: world.me.name,
} satisfies DeadlineRecord;

const close = {
  id: weeklyClose.id,
  kind: "standing-goal",
  title: weeklyClose.title,
  spaceId: "ops",
  ends: weeklyClose.ends,
  health: "on",
  healthLabel: goalHealth.on,
  owner: personOwner(weeklyClose.owner),
} satisfies DeadlineRecord;

function date(record: DeadlineRecord) {
  return record.kind === "standing-goal" ? record.ends[0] : record.due;
}

export const storyDeadlinesInput = {
  today,
  records: [refund, close, ...goals].sort((a, b) =>
    date(a).localeCompare(date(b)),
  ),
  viewer: world.me.name,
  scopeIds: ["research"],
} satisfies Pick<DeadlinesProps, "today" | "viewer" | "scopeIds" | "records">;

export const storyDeadlinesWorstCase: readonly DeadlineRecord[] = [
  {
    ...refund,
    id: reconciliationRequest.id,
    title: reconciliationRequest.question,
    spaceId: reconciliationRequest.spaceId,
    asker: { kind: "agent", name: reconciliationRequest.asker.name },
  },
  ...(
    [
      [scenarioGoals.muller, "2026-10-02", "2026-11-02", "off"],
      [scenarioGoals.invoice, "2026-11-01", "2026-11-25", "risk"],
      [scenarioGoals.emeaClose, "2026-10-12", "2026-12-16", "on"],
    ] as const
  ).map(([goal, start, due, health]): DeadlineRecord => ({
    ...goal,
    kind: "goal",
    start,
    due,
    health,
    healthLabel: goalHealth[health],
    owner: personOwner(goal.owner),
  })),
  ...scenarioCloseBatches.map((batch): DeadlineRecord => ({
    ...batch,
    kind: "goal",
    spaceId: "research",
    start: "2026-11-03",
    health: "on",
    healthLabel: goalHealth.on,
    owner: personOwner("Priya Nair"),
  })),
];
