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

function entryTitle(title: string) {
  const entry = world.knowledge.find(({ title: label }) => label === title);
  if (!entry)
    throw new Error("A proposal preview requires a sample Knowledge entry.");
  return entry.title;
}

const reader = storyPerson(world.me.name);
const batches: readonly KnowledgeToReviewBatch[] = [
  {
    id: "harbor-refund-policy",
    proposer: storyAgent("Harbor"),
    space: storySpace("ops"),
    waitingOn: reader,
    changeCount: 2,
    entryTitles: [entryTitle("Refund policy"), "Returns window"],
    age: "2 h",
    ageMinutes: 120,
    canReview: true,
  },
  {
    id: "tide-onboarding-checklist",
    proposer: storyAgent("Tide"),
    space: storySpace("research"),
    waitingOn: reader,
    changeCount: 1,
    entryTitles: [entryTitle("Interviewer checklist")],
    age: "1 d",
    ageMinutes: 1440,
    canReview: true,
  },
  {
    id: "quill-crew-plan-limits",
    proposer: storyAgent("Quill"),
    space: storySpace("crew"),
    waitingOn: reader,
    changeCount: 1,
    entryTitles: [entryTitle("Crew plan limits")],
    age: "20 h",
    ageMinutes: 1200,
    canReview: true,
  },
  {
    id: "scout-vendor-list",
    proposer: storyAgent("Scout"),
    space: storySpace("ops"),
    waitingOn: storyPerson("Dana Brooks"),
    changeCount: 2,
    entryTitles: [entryTitle("Vendor list"), "Payment terms"],
    age: "4 d",
    ageMinutes: 5760,
    canReview: false,
  },
];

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
  batches: [
    {
      id: "vendor-master",
      proposer: {
        kind: "agent",
        id: "emea-reconciliation",
        name: "Reconciliation helper for EMEA",
        tone: "tint-1",
      },
      space: storySpace("ops"),
      waitingOn: reader,
      changeCount: 140,
      entryTitles: [
        "Überweisung an Müller GmbH",
        "請求書の確認",
        "Vendor master data for every EMEA supplier of the Rotterdam office",
      ],
      age: "34 d",
      ageMinutes: 49_000,
      canReview: true,
    },
    {
      id: "vendor-list-other-reviewer",
      proposer: storyAgent("Scout"),
      space: storySpace("ops"),
      waitingOn: storyPerson("Dana Brooks"),
      changeCount: 1,
      entryTitles: [entryTitle("Vendor list")],
      age: "4 min",
      ageMinutes: 4,
      canReview: false,
    },
  ],
} satisfies Pick<KnowledgeToReviewProps, "batches">;
