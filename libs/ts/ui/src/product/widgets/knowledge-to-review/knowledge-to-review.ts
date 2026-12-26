import type {
  WidgetFrameProps,
  WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import type { ActorIdentity } from "../../shared/actor-mark";

type Person = Extract<ActorIdentity, { kind: "person" }> & { id: string };
type Agent = Extract<ActorIdentity, { kind: "agent" }> & {
  id: string;
  harness?: string;
  sponsor?: Pick<Person, "id" | "name">;
};
type SpaceRef = { id: string; name: string };
type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type KnowledgeToReviewOrder =
  | "waiting-on-you-first"
  | "by-space"
  | "most-proposals";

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

export type KnowledgeToReviewProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  /** Pending batches visible to the reader before applying the saved Space scope. */
  batches: readonly KnowledgeToReviewBatch[];
  spaceFlags: readonly KnowledgeToReviewSpaceFlags[];
  reader: Pick<Person, "id">;
  /** Saved Space IDs for the data. The frame's scope controls are independent. */
  scopeIds?: readonly string[];
  order?: KnowledgeToReviewOrder;
  defaultOrder?: KnowledgeToReviewOrder;
  onOrderChange?: (order: KnowledgeToReviewOrder) => void;
  readOnly?: boolean;
  onReview?: (batch: KnowledgeToReviewBatch) => void;
  seeAll?: Destination;
};
