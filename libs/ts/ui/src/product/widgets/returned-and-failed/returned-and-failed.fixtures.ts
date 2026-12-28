import {
  goalOutcomes,
  unfiledOutcome,
  worstGoalOutcomes,
} from "../../story-data/outcome-examples";
import { worstAgentRoster } from "../../story-data/roster-examples";
import { world } from "../../story-data/world";
import { storyWorstGoals } from "../my-goals/my-goals.fixtures";
import type {
  AgentOutcomeCounts,
  ReturnedAndFailedAgentRecord,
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

function agentCounts(kinds: Partial<AgentOutcomeCounts>): AgentOutcomeCounts {
  return {
    resultsReturned: 0,
    resultsDeclined: 0,
    tasksFailed: 0,
    tasksCanceled: 0,
    ...kinds,
  };
}

function namedAgent(id: string) {
  const found =
    worstAgentRoster.find((row) => row.id === id) ??
    world.agents.find((row) => row.id === id);
  if (!found) throw new Error(`Missing story agent: ${id}`);
  return { id: found.id, agent: found.name, agentHref: `/agents/${found.id}` };
}

export const storyReturnedAndFailedAgents = [
  {
    ...namedAgent("juno"),
    current: 0,
    currentKinds: agentCounts({}),
  },
  {
    ...namedAgent("pixel"),
    current: 4,
    previous: 1,
    currentKinds: agentCounts({
      resultsReturned: 2,
      resultsDeclined: 1,
      tasksFailed: 1,
    }),
    previousKinds: agentCounts({ resultsReturned: 1 }),
  },
  {
    ...namedAgent("quill"),
    current: 3,
    previous: 4,
    currentKinds: agentCounts({ resultsReturned: 2, tasksCanceled: 1 }),
    previousKinds: agentCounts({ resultsReturned: 3, tasksFailed: 1 }),
  },
] satisfies readonly ReturnedAndFailedAgentRecord[];

export const storyReturnedAndFailedAgentsEmpty = [
  { ...namedAgent("juno"), current: 0, currentKinds: agentCounts({}) },
  {
    ...namedAgent("pixel"),
    current: 0,
    previous: 0,
    currentKinds: agentCounts({}),
    previousKinds: agentCounts({}),
  },
] satisfies readonly ReturnedAndFailedAgentRecord[];
