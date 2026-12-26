import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import type { Request } from "../../requests/request";
import type { GoalCheck } from "../goal-page/goal-model";
import type { UpdatesTabProps } from "../goal-page/updates-tab";
import type { GoalGateDraft } from "../new-goal/goal-setup-view";

export const goalGroups = [
  "Waiting on people",
  "Off track",
  "At risk",
  "Update missing",
  "On track",
  "Finished",
] as const;
export const goalHealthOrder = [
  "Off track",
  "Blocked goal",
  "At risk",
  "Update missing",
  "On track",
  "Proposed",
] as const;
export type GoalHealth = (typeof goalHealthOrder)[number];
export type GoalGate = string | GoalGateDraft;
export type GoalListCheck = GoalCheck & {
  targetTerms?: string;
  /** Suppresses drawing the target summary line when a fixture omits it. */
  hideTargetTerms?: true;
  mayDecide?: boolean;
};
export interface GoalListRequest {
  spaceId: string;
  goalKey: string;
  goalId?: string;
  id: string;
  recordId?: string;
  kind: "approval" | "proposal" | "change" | "confirm" | "blocked" | "offer";
  asker: string;
  askerId?: string;
  decider: string;
  deciderId?: string;
  question: string;
  age: string;
  minutes: number;
  terms?: string;
  proposal?: { goalId: string; version: number; request: Request };
  approval?: Request;
  confirmation?: { revision: number; preview: GoalConfirmation };
  mayDecide?: boolean;
}
interface GoalListWork {
  id: string;
  title: string;
  about: string;
}
export interface GoalListGoal {
  id: string;
  orgId?: string;
  spaceId: string;
  key: string;
  href: string;
  title: string;
  owner: string;
  ownerId: string;
  reason: string;
  checks: readonly GoalListCheck[];
  health?: GoalHealth;
  healthWithoutFailedChecks?: { health?: GoalHealth; reason: string };
  deferredReason?: string;
  settledConfirmationId?: string;
  finished?: "Achieved" | "Dropped";
  finishedOn?: string;
  /** ISO day the goal's work began. */
  started?: string;
  due?: string;
  period?: string;
  /** A standing goal's periods, oldest first. */
  periods?: readonly {
    id: string;
    label: string;
    outcome: "held" | "failed" | "missing" | "open";
  }[];
  /** ISO end of a standing goal's current period. */
  periodEnds?: string;
  updated?: string;
  spend?: number;
  budget?: number;
  agent?: {
    id?: string;
    name: string;
    harness?: string;
    tint?: 1 | 2 | 3;
    sponsor?: string;
  };
  request?: GoalListRequest;
  prompt?: { text: string; label: string };
  mayCheck?: boolean;
  updates?: UpdatesTabProps;
  statedHealth?: string;
  workSummary?: string;
  workQuestions?: readonly GoalListWork[];
  workResults?: readonly GoalListWork[];
  outcome?: string;
  constraints?: string;
  cadence?: string;
  gate?: GoalGate;
  addedGates?: readonly GoalGate[];
}

export function reviewedGoalProposal(goal: GoalListGoal, row: GoalListRequest) {
  const projection = row.proposal;
  if (!projection || !goal.id || projection.goalId !== goal.id) return;
  const { request, version } = projection;
  if (
    request.id !== row.id ||
    request.submittedVersion !== version ||
    request.target.section !== "goals" ||
    request.target.spaceId !== goal.spaceId ||
    request.target.objectKey !== goal.key ||
    request.reviewError
  )
    return;
  const { review } = request;
  if (
    row.kind === "proposal" &&
    review?.kind === "goal-terms" &&
    review.terms.version === version &&
    review.owner.id === goal.ownerId
  )
    return request;
  if (
    row.kind === "change" &&
    review?.kind === "goal" &&
    review.change.version === version
  )
    return request;
}

export function goalGates({
  gate,
  addedGates,
}: Pick<GoalListGoal, "gate" | "addedGates">) {
  return gate ? [gate, ...(addedGates ?? [])] : (addedGates ?? []);
}

export function goalGroup(goal: GoalListGoal): (typeof goalGroups)[number] {
  if (goal.finished) return "Finished";
  if (
    goal.health === "Proposed" ||
    (goal.request && goal.request.kind !== "approval")
  )
    return "Waiting on people";
  if (
    goal.health === "Off track" ||
    goal.health === "At risk" ||
    goal.health === "Update missing"
  )
    return goal.health;
  return "On track";
}

export function goalRank(goal: GoalListGoal) {
  return goal.finished
    ? goalHealthOrder.length
    : goalHealthOrder.indexOf(goal.health ?? "On track");
}

export function checkTally(checks: readonly GoalListCheck[]) {
  return {
    passed: checks.filter(({ state }) => state === "passed").length,
    total: checks.length,
  };
}

export function hasAchievementBasis(goal: GoalListGoal) {
  return (
    !goal.finished &&
    !goal.period &&
    goal.checks.length > 0 &&
    goal.checks.every(({ state }) => state === "passed")
  );
}

export function hasReviewBasis(goal: GoalListGoal) {
  return (
    !goal.finished &&
    !goal.period &&
    goal.checks.length > 0 &&
    goal.checks.every(
      ({ state, proof }) =>
        state === "passed" || (state === "claimed" && Boolean(proof)),
    )
  );
}
