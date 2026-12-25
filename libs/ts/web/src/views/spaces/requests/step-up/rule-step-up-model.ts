import type { KnowledgeReview } from "../../../../api/decision-review";
import type {
  PersonRequestDetail,
  RequestKnowledgeProposal,
} from "../../../../api/requests";

export type RuleStepUpOpener =
  { kind: "cli" } | { kind: "tool"; name: string } | null;

export type RuleStepUpAsker =
  | { kind: "person"; id: string; name: string; initials: string }
  | {
      kind: "agent";
      id: string;
      name: string;
      sponsorName: string;
      harness?: string;
      tone?: "tint-1" | "tint-2" | "tint-3";
    };

export type RuleStepUpOpenChange = {
  kind: "open";
  id: string;
  title: string;
  hash: string;
  revision: number;
  rationale: string | null;
  outdated: boolean;
  isReversal: boolean;
  canApprove: boolean;
  canDecline: boolean;
  proposal: KnowledgeReview & { complete: boolean; previousBody?: string };
};

export type RuleStepUpUnlistedOpenChange = {
  kind: "unlisted_open";
  id: string;
  title: string;
  hash: string;
  rationale: string | null;
  outdated: boolean;
};

export type RuleStepUpDecidedChange = {
  kind: "decided";
  id: string;
  title: string;
  status: Exclude<RequestKnowledgeProposal["status"], "pending">;
  decidedBy: string | null;
  decidedAt: string | null;
  time: string;
  channel?: string;
};

export type RuleStepUpChange =
  RuleStepUpOpenChange | RuleStepUpUnlistedOpenChange | RuleStepUpDecidedChange;

export type RuleStepUpModel = {
  token: string;
  namespaceId: string;
  namespaceSlug: string;
  spaceId: string;
  spaceSlug: string;
  spaceName: string;
  requestId: string;
  requestKey: string | null;
  status: PersonRequestDetail["status"];
  createdAt: string;
  age: string;
  asker: RuleStepUpAsker;
  opener: RuleStepUpOpener;
  waitsOnReader: boolean;
  target: { title: string; href?: string; objectKey?: string; space: string };
  inboxHref?: string;
  changes: RuleStepUpChange[];
  released: string[];
};

export type RuleStepUpRefusal = {
  code: string;
  detail: string;
  retryAt?: string;
  retryAtLabel?: string;
};

export type RuleStepUpCardState = {
  mode: "idle" | "confirming" | "declining";
  needsPassword: boolean;
  password: string;
  pending: boolean;
  refusal?: RuleStepUpRefusal;
  declineError?: string;
};

export const initialCardState: RuleStepUpCardState = {
  mode: "idle",
  needsPassword: false,
  password: "",
  pending: false,
};

export const initialsOf = (name: string) =>
  name
    .trim()
    .split(/\s+/)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() ?? "")
    .join("") || "?";
