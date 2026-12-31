import { agent, world } from "@lorebay/ui/story-data";
import type {
  ProposalDecision,
  ProposalNotMeControl,
} from "../api/proposal-decision";

const relayer = agent("quill");
export const relaySponsor = world.worstCase.long.name;

export const approvalQuote =
  "Yes, include the updated checklist in the crew guide. Keep the handoff notes beside the checklist so whoever takes the next shift can see who to contact and what still needs a decision.";
export const declineQuote =
  "Leave the existing wording until the next crew review.";

export function sampleProposalDecision(
  requestId: string,
  entryId: string,
  kind: "direct" | "approval" | "decline",
  eligible = true,
): ProposalDecision {
  if (kind === "direct") return { requestId, channel: "on the web" };
  return {
    requestId,
    channel: `in chat, relayed by ${kind === "approval" ? world.worstCase.agent.name : (relayer?.name ?? world.me.name)}`,
    relay: {
      attribution: null,
      sponsor: relaySponsor,
      quote: kind === "approval" ? approvalQuote : declineQuote,
    },
    notMe: !eligible
      ? undefined
      : kind === "approval"
        ? {
            operation: "not_me_knowledge",
            state: "available",
            entry: { id: entryId, key: entryId },
            version: 2,
          }
        : {
            operation: "not_me_request",
            state: "available",
            request: { id: requestId, key: requestId },
            decision: entryId,
            mode: "hold",
          },
  };
}

export const sampleProposalNotMe: ProposalNotMeControl = {
  run: () => Promise.resolve(undefined),
  refresh: () => {},
};
