import type { Translate } from "@lorebay/ui/messages";
import { editedByText } from "../../../shell/knowledge-credit";
import {
  inboxKnowledgeProposals,
  type InboxRequest,
} from "../../../api/requests";
import { isKnowledgeProposal } from "../../../tables/request-notice";

type DecisionCounts = {
  approved: number;
  declined: number;
  withdrawn: number;
  stale: number;
  takenBack: number;
};

export function knowledgeReceiptValues({
  approved,
  declined,
  withdrawn,
  stale,
  takenBack,
}: DecisionCounts) {
  const present = (count: number) => (count ? "yes" : "no");
  return {
    approved,
    declined,
    withdrawn,
    stale,
    takenBack,
    hasApproved: present(approved),
    hasDeclined: present(declined),
    hasWithdrawn: present(withdrawn),
    hasStale: present(stale),
    hasTakenBack: present(takenBack),
    sep1: present(approved && (declined || withdrawn || stale || takenBack)),
    sep2: present(declined && (withdrawn || stale || takenBack)),
    sep3: present(withdrawn && (stale || takenBack)),
    sep4: present(stale && takenBack),
  };
}

export function knowledgeReceipt(t: Translate, counts: DecisionCounts) {
  return t(
    "web.requests.resolved.knowledgeBatchReceipt",
    knowledgeReceiptValues(counts),
  );
}

export function proposalDifference(
  words: InboxRequest["words"],
  proposalId: string,
): string[] | undefined {
  if (!words || !("proposals" in words)) return undefined;
  const item = words.proposals.find(({ id }) => id === proposalId);
  return item && "difference" in item && Array.isArray(item.difference)
    ? item.difference
    : undefined;
}

export function editedKnowledgeReceipt(
  t: Translate,
  proposals: readonly unknown[],
) {
  const parsed = inboxKnowledgeProposals.safeParse(proposals);
  const proposal = parsed.data?.length === 1 ? parsed.data[0] : undefined;
  return proposal?.status === "approved" && proposal.edited
    ? editedByText(t, proposal.decided_by ?? undefined)
    : undefined;
}

export function knowledgeBatchOutcome(
  t: Translate,
  row: {
    kind: string;
    target: { kind: string } | null;
    proposals: readonly unknown[];
    words: InboxRequest["words"];
  },
  resolution: Pick<
    NonNullable<InboxRequest["resolution"]>,
    "bound" | "decision" | "not_me" | "outcome_names_take_back"
  >,
) {
  if (row.proposals.length < 2 || !isKnowledgeProposal(row)) return;
  const proposals = inboxKnowledgeProposals.safeParse(row.proposals);
  if (!proposals.success) return;
  const standing = proposals.data.filter(({ taken_back_by }) => !taken_back_by);
  const approved = standing.filter(({ status }) => status === "approved");
  const rejected = standing.filter(({ status }) => status === "rejected");
  const dismissed = standing.filter(({ status }) => status === "dismissed");
  const { bound, decision, not_me, outcome_names_take_back } = resolution;
  const closingStatus =
    decision === "approve_knowledge"
      ? "approved"
      : decision === "decline_knowledge"
        ? "rejected"
        : decision === "dismiss_knowledge"
          ? "dismissed"
          : undefined;
  const [last, previous] =
    typeof bound.proposal === "string"
      ? [proposals.data.find(({ id }) => id === bound.proposal)]
      : proposals.data
          .filter(({ status }) => status === closingStatus)
          .toSorted(
            (first, second) =>
              Date.parse(second.decided_at ?? "") -
              Date.parse(first.decided_at ?? ""),
          );
  const closing =
    last && (!previous || last.decided_at !== previous.decided_at)
      ? last
      : undefined;
  const title = closing?.proposed_title;
  const takenBackBy =
    closing?.taken_back_by ??
    (not_me?.state === "voided" ? not_me.voided_by.name : undefined);
  return {
    summary: knowledgeReceipt(t, {
      approved: approved.length,
      declined: rejected.length + dismissed.length,
      withdrawn: standing.filter(({ status }) => status === "withdrawn").length,
      stale: standing.filter(({ status }) => status === "stale").length,
      takenBack: proposals.data.length - standing.length,
    }),
    closing: t("web.requests.resolved.closingKnowledgeDecision", {
      decision,
      named: title ? "yes" : "no",
      title: title ? `\u2068${title}\u2069` : "",
      takeBack: takenBackBy
        ? "named"
        : outcome_names_take_back
          ? "unnamed"
          : "none",
      name: takenBackBy ? `\u2068${takenBackBy}\u2069` : "",
    }),
    decisions: proposals.data.map((proposal) => {
      const difference = proposalDifference(row.words, proposal.id);
      return {
        id: proposal.id,
        words: t("web.requests.resolved.knowledgeChangeOutcome", {
          title: `\u2068${proposal.proposed_title}\u2069`,
          status: proposal.taken_back_by ? "takenBack" : proposal.status,
          name: proposal.taken_back_by
            ? `\u2068${proposal.taken_back_by}\u2069`
            : "",
        }),
        actor: proposal.decided_by,
        reason:
          proposal.edited &&
          proposal.status === "approved" &&
          proposal.decided_by
            ? editedByText(t, proposal.decided_by)
            : proposal.reject_reason,
        ...(difference ? { difference } : {}),
      };
    }),
  };
}
