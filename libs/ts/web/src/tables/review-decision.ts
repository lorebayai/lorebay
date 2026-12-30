import type { DecisionReview } from "../api/decision-review";
import type { InboxDecision, InboxRequest } from "../api/requests";

export type ReviewDecision = Pick<InboxDecision, "operation" | "bound">;

export function hasReview(
  decision: ReviewDecision,
  review: DecisionReview | undefined,
  words?: InboxRequest["words"],
): boolean {
  switch (decision.operation) {
    case "accept_task":
    case "return_task":
    case "decline_task":
      return (
        review?.kind === "result" &&
        review.task.result.version === decision.bound.version
      );
    case "approve_knowledge":
    case "decline_knowledge":
    case "dismiss_knowledge": {
      const proposal =
        review?.kind === "knowledge" &&
        review.proposals.find(
          ({ id, change }) =>
            id === decision.bound.proposal &&
            (decision.operation === "dismiss_knowledge" ||
              change.hash === decision.bound.hash),
        );
      return Boolean(
        proposal &&
        proposal.state === "open" &&
        (decision.operation !== "approve_knowledge" ||
          (proposal.complete &&
            !proposal.rule_change &&
            !proposal.out_of_date)),
      );
    }
    case "decline_goal":
      if (!words || !("proposals" in words)) return true;
      return review?.kind === "goal" || review?.kind === "goal-terms";
    case "approve_goal":
      return review?.kind === "goal"
        ? review.change.id === decision.bound.goal &&
            review.change.version === decision.bound.version
        : review?.kind === "goal-terms";
    default:
      return true;
  }
}
