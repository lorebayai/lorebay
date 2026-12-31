import type { Translate } from "@lorebay/ui/messages";
import {
  proposalDecisionSource,
  proposalNotMe,
  type ProposalDecision,
} from "../../../api/proposal-decision";
import { channelWords } from "./goal-outcome";

export function projectProposalDecision(
  t: Translate,
  requestId: string,
  proposal: Parameters<typeof proposalDecisionSource>[0],
  legacy?: Parameters<typeof proposalDecisionSource>[1],
): ProposalDecision | undefined {
  const source = proposalDecisionSource(proposal, legacy);
  if (!source) return;
  const channel = channelWords(t, source);
  if ("relay" in source && source.relay)
    return {
      requestId,
      channel,
      relay: {
        attribution: source.relay.attribution,
        sponsor: source.relay.sponsor.name,
        quote: source.relay.quote,
      },
      notMe: proposalNotMe(proposal, requestId, source.not_me),
    };
  if (channel) return { requestId, channel };
}
