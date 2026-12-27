import type { Translate } from "@lorebay/ui/messages";

type DecisionCounts = {
  approved: number;
  declined: number;
  withdrawn: number;
  stale: number;
};

export function knowledgeReceiptValues({
  approved,
  declined,
  withdrawn,
  stale,
}: DecisionCounts) {
  const present = (count: number) => (count ? "yes" : "no");
  return {
    approved,
    declined,
    withdrawn,
    stale,
    hasApproved: present(approved),
    hasDeclined: present(declined),
    hasWithdrawn: present(withdrawn),
    hasStale: present(stale),
    sep1: present(approved && (declined || withdrawn || stale)),
    sep2: present(declined && (withdrawn || stale)),
    sep3: present(withdrawn && stale),
  };
}

export function knowledgeReceipt(t: Translate, counts: DecisionCounts) {
  return t(
    "web.knowledgeReview.focusedReview.receipt",
    knowledgeReceiptValues(counts),
  );
}
