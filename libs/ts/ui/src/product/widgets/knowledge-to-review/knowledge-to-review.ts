import type { ActorIdentity } from "../../shared/actor-mark";

type Person = Extract<ActorIdentity, { kind: "person" }> & { id: string };
type Agent = Extract<ActorIdentity, { kind: "agent" }> & {
  id: string;
  bareName?: string;
  harness?: string;
  sponsor?: Pick<Person, "id" | "name">;
};
type SpaceRef = { id: string; name: string };

export type KnowledgeToReviewBatch = {
  id: string;
  proposer: Person | Agent;
  space: SpaceRef;
  waitingOn: Pick<Person, "id" | "name">;
  /** Full proposal count, which can exceed the number of preview titles. */
  changeCount: number;
  entryTitles: readonly string[];
  age: string;
  /** Nonnegative minutes elapsed at the widget's reporting time. */
  ageMinutes: number;
  canReview: boolean;
};

export type KnowledgeToReviewSpaceFlags = {
  space: SpaceRef;
  changesWaiting: number;
  brokenLinks: number;
  reviewDatesPassed: number;
};

export type KnowledgeToReviewProps = {
  reader: Pick<Person, "id">;
  batches: readonly KnowledgeToReviewBatch[];
  spaceFlags: readonly KnowledgeToReviewSpaceFlags[];
};
