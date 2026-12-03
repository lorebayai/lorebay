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

function update(name: string, text: string, age: string): SinceYouLookedUpdate {
  return { author: author(name), text, age };
}

const changes = [
  {
    id: ops.id,
    name: ops.name,
    counts: {
      goal: 1,
      result: 2,
      answer: 1,
      knowledge: 1,
      "people-and-scratchpads": 1,
    },
    update: update(
      "Tide",
      "Customer stories: 6 of 9 interviews coded.",
      "20 min",
    ),
    goals: [
      {
        id: support.key,
        name: support.name,
        counts: { goal: 1, result: 2, knowledge: 1 },
      },
      { id: hiring.key, name: hiring.name, counts: { answer: 1 } },
      {
        id: "outside-any-goal",
        name: "Outside any goal",
        counts: { "people-and-scratchpads": 1 },
      },
    ],
  },
  {
    id: pricing.id,
    name: pricing.name,
    counts: { goal: 2, result: 3, answer: 1, knowledge: 2 },
    goals: [
      {
        id: partner.key,
        name: partner.name,
        counts: { goal: 2, result: 2, answer: 1 },
      },
    ],
    update: update(
      "Quill",
      "Old coupons retired. The pricing page check is next.",
      "1 d",
    ),
  },
  {
    id: finance.id,
    name: finance.name,
    counts: { result: 2, answer: 1 },
    update: { noUpdateSince: "Nov 13" },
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
  changes: [
    {
      id: "emea",
      name: "EMEA month-end close and vendor reconciliation for the Rotterdam office",
      counts: { goal: 400, result: 620, answer: 180, knowledge: 40 },
      update: update(
        "Reconciliation helper for EMEA",
        "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?",
        "4 min",
      ),
    },
    {
      id: "invoice",
      name: "請求書の確認",
      counts: { goal: 2 },
      update: update("Quill", "請求書の確認", "1 d"),
    },
    {
      id: "vendor",
      name: "Überweisung an Müller GmbH",
      counts: { answer: 3 },
      update: { noUpdateSince: "Oct 2" },
    },
    ...["Support", "Sales", "Legal", "Docs", "Design", "Hiring"].map(
      (name, index) => ({
        id: name.toLowerCase(),
        name,
        counts: { goal: index % 2, result: 1 },
      }),
    ),
  ],
} satisfies SinceYouLookedProps;
