import { world } from "../../story-data/world";
import { storyWorstGoals } from "../my-goals/my-goals.fixtures";
import type {
  ReturnedAndFailedProps,
  ReturnedAndFailedRecord,
} from "./returned-and-failed";

type OutcomeDetails = Omit<ReturnedAndFailedRecord, "id" | "goal" | "spaceId">;
type Kinds = NonNullable<OutcomeDetails["currentKinds"]>;

function windowCounts(kinds: Partial<Kinds>): Kinds {
  return {
    checksFailed: 0,
    resultsReturned: 0,
    resultsDeclined: 0,
    tasksFailed: 0,
    ...kinds,
  };
}

function windows(current: Partial<Kinds>, previous: Partial<Kinds> = {}) {
  const total = (kinds: Partial<Kinds>) =>
    Object.values(kinds).reduce((sum, count) => sum + count, 0);
  return {
    current: total(current),
    previous: total(previous),
    currentKinds: windowCounts(current),
    previousKinds: windowCounts(previous),
  };
}

const outcomes: Readonly<Record<string, OutcomeDetails>> = {
  "Crew launch": {
    ...windows({ checksFailed: 1, tasksFailed: 1 }),
    reasons: [
      "Draft 1 promised 50 users",
      "Can't open the launch email preview",
    ],
  },
  "Vendor payments": windows({}, { tasksFailed: 1 }),
  "Crew pricing page": {
    ...windows({ resultsReturned: 1 }, { resultsReturned: 2 }),
    reasons: ["Missing the student discount"],
  },
  "Q4 customer stories": windows({}, { resultsReturned: 1 }),
  "Customer interview round": windows({}),
  "Crew launch webinar": {
    ...windows({ resultsReturned: 1 }),
    reasons: ["FAQ quotes the old prices"],
  },
};

const unfiled = {
  id: "ops-unfiled",
  spaceId: "research",
  ...windows({}, { resultsDeclined: 1 }),
} satisfies ReturnedAndFailedRecord;

export const storyReturnedAndFailedInput = {
  records: [
    ...world.goals.flatMap(({ key, name, space }) => {
      const outcome = outcomes[name];
      return outcome
        ? [{ id: `${space}-${key}`, spaceId: space, goal: name, ...outcome }]
        : [];
    }),
    unfiled,
  ],
} satisfies Pick<ReturnedAndFailedProps, "records">;

const worstOutcomes: Readonly<Record<string, OutcomeDetails>> = {
  "Reconcile every vendor invoice from the October and November batches before the year closes":
    {
      ...windows({ tasksFailed: 39, resultsDeclined: 2 }),
      reasons: ["Can't open the bank export", "No update for 7 days"],
    },
  "Überweisung an Müller GmbH": windows({}, { tasksFailed: 140 }),
  請求書の確認: {
    ...windows({ resultsDeclined: 1 }, { checksFailed: 1 }),
    reasons: ["Wrong currency"],
  },
};

export const storyReturnedAndFailedWorstCase = [
  ...storyWorstGoals.flatMap(({ id, name, space }) => {
    const outcome = worstOutcomes[name];
    return outcome && space
      ? [{ id, spaceId: space.id, goal: name, ...outcome }]
      : [];
  }),
  { ...unfiled, ...windows({}) },
] satisfies readonly ReturnedAndFailedRecord[];
