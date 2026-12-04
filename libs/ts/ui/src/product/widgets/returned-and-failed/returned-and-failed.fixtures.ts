import {
  goalOutcomes,
  unfiledOutcome,
  worstGoalOutcomes,
} from "../../story-data/outcome-examples";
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

export const storyReturnedAndFailedInput = {
  records: [
    ...world.goals.flatMap(({ key, name, space }) => {
      const outcome = goalOutcomes[key];
      return outcome
        ? [
            {
              id: `${space}-${key}`,
              spaceId: space,
              goal: name,
              ...windows(outcome.current ?? {}, outcome.previous),
              reasons: outcome.reasons,
            },
          ]
        : [];
    }),
    {
      id: unfiledOutcome.id,
      spaceId: unfiledOutcome.spaceId,
      ...windows({}, unfiledOutcome.previous),
    },
  ],
} satisfies Pick<ReturnedAndFailedProps, "records">;

export const storyReturnedAndFailedWorstCase = [
  ...storyWorstGoals.flatMap(({ id, name, space }) => {
    const outcome = worstGoalOutcomes[id];
    return outcome && space
      ? [
          {
            id,
            spaceId: space.id,
            goal: name,
            ...windows(outcome.current ?? {}, outcome.previous),
            reasons: outcome.reasons,
          },
        ]
      : [];
  }),
  { id: unfiledOutcome.id, spaceId: unfiledOutcome.spaceId, ...windows({}) },
] satisfies readonly ReturnedAndFailedRecord[];
