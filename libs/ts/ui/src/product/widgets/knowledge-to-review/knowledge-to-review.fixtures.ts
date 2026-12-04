import {
  knowledgeBatchSamples,
  knowledgeStressBatches,
} from "../../story-data/knowledge-examples";
import { scenarioAgents } from "../../story-data/scenario-cast";
import { agent, person, space, world } from "../../story-data/world";
import type {
  KnowledgeToReviewBatch,
  KnowledgeToReviewProps,
  KnowledgeToReviewSpaceFlags,
} from "./knowledge-to-review";

function storyPerson(name: string): KnowledgeToReviewBatch["waitingOn"] {
  const entry = person(name);
  if (!entry)
    throw new Error(
      "The review example requires a person from the sample cast.",
    );
  return { id: entry.id, name: entry.name };
}

function storySpace(id: string): KnowledgeToReviewBatch["space"] {
  const entry = space(id);
  if (!entry)
    throw new Error(
      "The review example requires a sample space for each batch.",
    );
  return { id: entry.id, name: entry.name };
}

function storyAgent(
  name: string,
): Extract<KnowledgeToReviewBatch["proposer"], { kind: "agent" }> {
  const entry = agent(name);
  if (!entry)
    throw new Error(
      "The review example requires a sample agent for agent proposals.",
    );
  const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
  return {
    kind: "agent",
    id: entry.id,
    name: entry.name,
    tone: tones[entry.tint],
    harness: entry.harness,
    sponsor: storyPerson(entry.sponsor),
  };
}

const reader = storyPerson(world.me.name);
const batches: readonly KnowledgeToReviewBatch[] = knowledgeBatchSamples.map(
  ({ proposer, spaceId, waitingOn, ...row }) => ({
    ...row,
    proposer: storyAgent(proposer),
    space: storySpace(spaceId),
    waitingOn: storyPerson(waitingOn),
  }),
);

const flagCounts = {
  research: [1, 2, 1],
  ops: [4, 1, 0],
  crew: [1, 0, 1],
} as const;
const spaceFlags: readonly KnowledgeToReviewSpaceFlags[] = Object.entries(
  flagCounts,
).map(([id, [changesWaiting, brokenLinks, reviewDatesPassed]]) => ({
  space: storySpace(id),
  changesWaiting,
  brokenLinks,
  reviewDatesPassed,
}));

export const storyKnowledgeToReviewInput = {
  reader,
  batches,
  spaceFlags,
} satisfies KnowledgeToReviewProps;

export const storyKnowledgeToReviewWaitingOnReader = batches.reduce(
  (total, batch) =>
    total + (batch.waitingOn.id === reader.id ? batch.changeCount : 0),
  0,
);

export const storyKnowledgeToReviewWorstCase = {
  batches: knowledgeStressBatches.map(
    ({ proposer, spaceId, waitingOn, ...row }): KnowledgeToReviewBatch => ({
      ...row,
      proposer:
        proposer === scenarioAgents.emea.name
          ? { kind: "agent", ...scenarioAgents.emea, tone: "tint-1" }
          : storyAgent(proposer),
      space: storySpace(spaceId),
      waitingOn: storyPerson(waitingOn),
    }),
  ),
} satisfies Pick<KnowledgeToReviewProps, "batches">;
