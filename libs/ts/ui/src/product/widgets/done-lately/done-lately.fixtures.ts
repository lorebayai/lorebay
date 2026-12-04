import { outcomeSamples } from "../../story-data/work-examples";
import { scenarioAgents } from "../../story-data/scenario-cast";
import { scenarioGoals } from "../../story-data/work-examples";
import { agent, person, space, world } from "../../story-data/world";
import {
  storyLatestResults,
  storyLatestResultPreviews,
} from "../latest-results/latest-results.fixtures";
import type {
  DoneLatelyGoal,
  DoneLatelyProps,
  DoneLatelyResult,
} from "./done-lately";
import type { DoneLatelyWeek } from "./done-lately-data";

const today = "2026-11-21";
const monday = "2026-11-16";
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function required<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "The recent results example requires a sample record for each reference.",
    );
  return value;
}

function spaceRef(id: string) {
  const record = required(space(id));
  return { id: record.id, name: record.name };
}

const ops = spaceRef("research");
const finance = spaceRef("ops");
const pricing = spaceRef("crew");
const tide = required(agent("Tide"));
const quill = required(agent("Quill"));
const dana = required(person("Dana Brooks"));
const priya = required(person("Priya Nair"));

const achieved = required(
  world.goals.find((goal) => goal.state === "achieved"),
);
const goal: DoneLatelyGoal = {
  id: achieved.key,
  title: achieved.name,
  space: spaceRef(achieved.space),
  agent: { name: tide.name, tone: tones[tide.tint] },
  achievedOn: achieved.achievedOn,
  checks: achieved.passed,
};

const results = storyLatestResults.flatMap((result) => {
  if (result.review !== "accepted" || !result.reviewedOn || !result.reviewedBy)
    return [];
  const day = result.reviewedOn.split(" ")[1];
  return [
    {
      id: result.id,
      title: result.title,
      space: result.space,
      agent: result.agent,
      file: result.file,
      acceptedOn: `2026-11-${day ?? ""}`,
      acceptedBy: result.reviewedBy.name,
    } satisfies DoneLatelyResult,
  ];
});

const weeks = (
  [
    ["2026-09-28", 2],
    ["2026-10-05", 3],
    ["2026-10-12", 1],
    ["2026-10-19", 4],
    ["2026-10-26", 2],
    ["2026-11-02", 3],
    ["2026-11-09", 2],
    [monday, 4],
  ] as const
).map(([weekOf, resultsAccepted]) => ({
  spaceId: ops.id,
  weekOf,
  goalsAchieved: weekOf === monday ? 1 : 0,
  resultsAccepted,
})) satisfies DoneLatelyWeek[];

export const storyDoneLatelyHome = {
  today,
  goals: [goal],
  results,
  weeks,
  seeAll: { href: `/${world.org.name.toLowerCase()}/home/outcomes` },
} satisfies DoneLatelyProps;

export const storyDoneLatelyGallery = {
  ...storyDoneLatelyHome,
  size: "S",
} satisfies DoneLatelyProps;

export const storyDoneLatelyHidden = {
  ...storyDoneLatelyHome,
  goals: [{ ...goal, achievedOn: "2026-11-15" }],
  weeks: weeks.map((week) => ({
    ...week,
    goalsAchieved: week.weekOf === "2026-11-09" ? 1 : 0,
    resultsAccepted: week.weekOf === "2026-11-16" ? 0 : week.resultsAccepted,
  })),
} satisfies DoneLatelyProps;

const reconciliation = {
  name: scenarioAgents.emea.name,
  tone: "tint-1",
} as const;
const worstResults = [
  {
    id: outcomeSamples.november.id,
    title: outcomeSamples.november.title,
    agent: reconciliation,
    space: finance,
    acceptedOn: today,
    acceptedBy: dana.name,
    file: {
      kind: outcomeSamples.november.kind,
      facts: outcomeSamples.november.facts,
    },
  },
  {
    id: outcomeSamples.coupon.id,
    title: outcomeSamples.coupon.title,
    agent: { name: quill.name, tone: tones[quill.tint] },
    space: pricing,
    acceptedOn: "2026-11-20",
    acceptedBy: priya.name,
    file: {
      kind: "CSV",
      facts: "212 rows",
      preview: storyLatestResultPreviews["coupon-export.csv"],
    },
  },
] satisfies DoneLatelyResult[];

export const storyDoneLatelyWorstCase = {
  ...storyDoneLatelyHome,
  goals: [
    {
      id: scenarioGoals.reconciliation.id,
      title: scenarioGoals.reconciliation.title,
      agent: reconciliation,
      space: spaceRef(scenarioGoals.reconciliation.spaceId),
      achievedOn: today,
      checks: 12,
    },
  ],
  results: worstResults,
  weeks: [
    {
      weekOf: monday,
      spaceId: finance.id,
      goalsAchieved: 1,
      resultsAccepted: 139,
    },
    {
      weekOf: monday,
      spaceId: pricing.id,
      goalsAchieved: 0,
      resultsAccepted: 1,
    },
  ],
} satisfies DoneLatelyProps;

const seventh = required(worstResults[1]);
export const storyDoneLatelyOrdering = {
  ...storyDoneLatelyHome,
  goals: [
    { ...goal, id: "prior-week", achievedOn: "2026-11-15" },
    { ...goal, achievedOn: monday },
    { ...goal, id: "future", achievedOn: "2026-11-22" },
  ],
  results: [
    required(worstResults[0]),
    ...results,
    seventh,
    ...outcomeSamples.extra.map((sample) => ({ ...seventh, ...sample })),
  ],
  weeks: [
    ...weeks,
    {
      weekOf: monday,
      spaceId: finance.id,
      goalsAchieved: 0,
      resultsAccepted: 1,
    },
    {
      weekOf: monday,
      spaceId: pricing.id,
      goalsAchieved: 0,
      resultsAccepted: 4,
    },
  ],
} satisfies DoneLatelyProps;
