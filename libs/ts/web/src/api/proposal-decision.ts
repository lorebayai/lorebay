import type { z } from "zod";
import type { inboxKnowledgeProposal, InboxRequest, NotMe } from "./requests";

type Proposal = Pick<
  z.output<typeof inboxKnowledgeProposal>,
  | "id"
  | "status"
  | "target"
  | "erased"
  | "taken_back_by"
  | "relayed"
  | "channel"
  | "channel_code"
  | "channel_values"
>;
type Resolution = NonNullable<InboxRequest["resolution"]>;
export type ProposalNotMe = Extract<
  NotMe,
  | { operation: "not_me_knowledge"; version: number; state: "available" }
  | { operation: "not_me_request"; state: "available" | "held" }
>;

export type ProposalDecision = {
  requestId: string;
  channel: string;
  relay?: { attribution: string | null; sponsor: string; quote: string | null };
  notMe?: ProposalNotMe;
};

export type ProposalNotMeControl = {
  run: (
    requestId: string,
    proposalId: string,
    target: ProposalNotMe,
  ) => Promise<string | undefined>;
  locked?: (requestId: string) => boolean;
  refresh: () => void;
  keepHold?: () => () => void;
};

export function legacyProposalId(
  proposals: readonly Proposal[],
  resolution: Resolution | null | undefined,
) {
  if (
    !resolution ||
    !["approve_knowledge", "decline_knowledge", "dismiss_knowledge"].includes(
      resolution.decision,
    )
  )
    return;
  if (typeof resolution.bound.proposal === "string")
    return proposals.find(({ id }) => id === resolution.bound.proposal)?.id;
  if (proposals.length === 1) return proposals[0]?.id;
  const target = resolution.not_me;
  if (
    resolution.decision !== "approve_knowledge" ||
    target?.operation !== "not_me_knowledge"
  )
    return;
  const matching = proposals.filter(
    ({ status, target: entry }) =>
      status === "approved" && entry.id === target.entry.id,
  );
  if (matching.length === 1) return matching[0]?.id;
}

export function proposalDecisionSource(
  proposal: Proposal,
  legacy?: Resolution | null,
) {
  if (
    proposal.erased ||
    proposal.taken_back_by ||
    !["approved", "resolved", "rejected", "dismissed"].includes(proposal.status)
  )
    return;
  if (proposal.relayed) return proposal.relayed;
  if (proposal.channel || proposal.channel_code) return proposal;
  if (legacy?.not_me?.state !== "voided") return legacy ?? undefined;
}

export function proposalNotMe(
  proposal: Proposal,
  requestId: string,
  target: NotMe | null | undefined,
): ProposalNotMe | undefined {
  if (
    target?.operation === "not_me_knowledge" &&
    target.state === "available" &&
    target.version !== undefined &&
    (proposal.status === "approved" || proposal.status === "resolved") &&
    target.entry.id === proposal.target.id
  )
    return target;
  if (
    target?.operation === "not_me_request" &&
    target.state !== "voided" &&
    proposal.status === "rejected" &&
    target.request.id === requestId
  )
    return target;
}

export function currentProposalNotMe(
  proposals: readonly Proposal[],
  requestId: string,
  proposalId: string,
  resolution?: Resolution | null,
) {
  const proposal = proposals.find(({ id }) => id === proposalId);
  if (!proposal) return;
  const source = proposalDecisionSource(
    proposal,
    legacyProposalId(proposals, resolution) === proposalId
      ? resolution
      : undefined,
  );
  if (source && "not_me" in source)
    return proposalNotMe(proposal, requestId, source.not_me);
}

export function matchesProposalNotMe(
  current: ProposalNotMe | undefined,
  submitted: NotMe,
) {
  if (!current || current.state !== submitted.state) return false;
  if (current.operation === "not_me_knowledge")
    return (
      submitted.operation === "not_me_knowledge" &&
      current.entry.id === submitted.entry.id &&
      current.version === submitted.version
    );
  return (
    submitted.operation === "not_me_request" &&
    current.request.id === submitted.request.id &&
    current.decision === submitted.decision &&
    current.mode === submitted.mode &&
    (current.state !== "held" ||
      (submitted.state === "held" && current.hold.id === submitted.hold.id))
  );
}
