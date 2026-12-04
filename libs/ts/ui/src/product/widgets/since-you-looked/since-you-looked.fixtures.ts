import {
  catchupCounts,
  catchupScenarioSpaces,
  catchupUpdates,
} from "../../story-data/activity-examples";
import { agent, goalChecks, space, world } from "../../story-data/world";
import type {
  SinceYouLookedProps,
  SinceYouLookedSpaceChanges,
  SinceYouLookedUpdate,
} from "./since-you-looked";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
function required<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "The catch-up example requires sample records for every change.",
    );
  return value;
}

const ops = required(space("research"));
const pricing = required(space("crew"));
const finance = required(space("ops"));
const partner = required(
  world.goals.find(({ space, key }) => space === pricing.id && key === "G-1"),
);
const support = required(
  world.goals.find(({ space, key }) => space === ops.id && key === "G-2"),
);
const hiring = required(
  world.goals.find(({ name }) => name === "Customer interview round"),
);

function author(name: string) {
  const record = agent(name);
  return { name, tone: record ? tones[record.tint] : tones[1] };
}

function update(record: {
  agent: string;
  text: string;
  age: string;
}): SinceYouLookedUpdate {
  return { author: author(record.agent), text: record.text, age: record.age };
}

const changes = [
  {
    id: ops.id,
    name: ops.name,
    counts: catchupCounts.research.counts,
    update: update(catchupUpdates.research),
    goals: [
      {
        id: support.key,
        name: support.name,
        counts: catchupCounts.research.goal,
      },
      {
        id: hiring.key,
        name: hiring.name,
        counts: catchupCounts.research.hiring,
      },
      {
        id: "outside-any-goal",
        name: "Outside any goal",
        counts: catchupCounts.research.unfiled,
      },
    ],
  },
  {
    id: pricing.id,
    name: pricing.name,
    counts: catchupCounts.crew.counts,
    goals: [
      {
        id: partner.key,
        name: partner.name,
        counts: catchupCounts.crew.goal,
      },
    ],
    update: update(catchupUpdates.crew),
  },
  {
    id: finance.id,
    name: finance.name,
    counts: catchupCounts.ops,
    update: catchupUpdates.ops,
  },
] satisfies readonly SinceYouLookedSpaceChanges[];

export const storySinceYouLookedHome = {
  changes,
  seeAll: { href: "/feed" },
} satisfies SinceYouLookedProps;

export const storySinceYouLookedInOps = {
  changes,
  space: { id: ops.id, name: ops.name },
  seeAll: { href: "/spaces/research/activity" },
} satisfies SinceYouLookedProps;

export const storySinceYouLookedFirstVisit = {
  changes: [],
  firstVisit: {
    space: { id: ops.id, name: ops.name },
    viewer: world.me.name,
    goals: world.goals
      .filter((goal) => goal.state !== "achieved")
      .filter(({ space }) => space === ops.id)
      .map((goal) => {
        const failure = goal.checks.find(({ state }) => state === "failed");
        return {
          id: goal.key,
          status: {
            name: goal.name,
            due: goal.due,
            state: goal.state,
            checks: goalChecks(goal),
            reason:
              "reason" in goal
                ? goal.reason
                : failure
                  ? [`${failure.key} failed`, failure.when]
                      .filter(Boolean)
                      .join(" · ")
                  : undefined,
          },
          agent: author(goal.agent),
          waitingFor: world.requests.some(
            (request) => "goal" in request && request.goal === goal.name,
          )
            ? world.me.name
            : undefined,
        };
      }),
  },
  seeAll: { href: "/spaces/research/goals?sort=health" },
} satisfies SinceYouLookedProps;

export const storySinceYouLookedWorstCase = {
  changes: catchupScenarioSpaces.map(({ update: latest, ...record }) => ({
    ...record,
    update: latest && ("agent" in latest ? update(latest) : latest),
  })),
} satisfies SinceYouLookedProps;
