import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import type { Request } from "../../requests/request";
import { goalDate, utcDay, type GoalCheck } from "../goal-page/goal-model";
import type { UpdatesTabProps } from "../goal-page/updates-tab";
import type { GoalGateDraft } from "../new-goal/goal-setup-view";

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

export function scopedGoalRequest(
  goal: GoalListGoal,
): GoalListRequest | undefined {
  const request = goal.request;
  if (!request) return undefined;
  if (
    request.spaceId !== goal.spaceId ||
    request.goalKey !== goal.key ||
    (request.goalId && request.goalId !== goal.id)
  ) {
    return undefined;
  }
  return request;
}

export function goalWaitsOnReader(
  goal: GoalListGoal,
  readerId: string,
): boolean {
  if (goal.finished || !readerId) return false;
  const request = scopedGoalRequest(goal);
  return Boolean(request?.deciderId && request.deciderId === readerId);
}

export function goalWaitsOnOther(
  goal: GoalListGoal,
  readerId: string,
): GoalListRequest | undefined {
  if (goal.finished) return undefined;
  const request = scopedGoalRequest(goal);
  if (!request) return undefined;
  if (readerId && request.deciderId === readerId) return undefined;
  if (request.deciderId || request.decider) return request;
  return undefined;
}

export function goalDaysLate(
  goal: GoalListGoal,
  today: string,
  reference: string,
): number {
  if (goal.finished || goal.period) return 0;
  const due = goalDate(goal.due, reference);
  if (!due) return 0;
  const days = utcDay(today) - utcDay(due);
  return days > 0 ? days : 0;
}

export function goalUrgencyRank(
  goal: GoalListGoal,
  readerId: string,
  today: string,
  reference: string,
): number {
  if (goalWaitsOnReader(goal, readerId)) return 0;
  if (goalDaysLate(goal, today, reference) > 0) return 1;
  if (goal.health === "Off track" || goal.health === "Blocked goal") return 2;
  if (goal.health === "At risk") return 3;
  if (goalWaitsOnOther(goal, readerId)) return 4;
  return 5;
}

export function goalLastChange(goal: GoalListGoal): string | undefined {
  if (goal.health === "Update missing") return goal.reason;
  const updates = goal.updates?.updates;
  if (updates?.length) {
    const latest = [...updates].sort(
      (a, b) => Date.parse(b.date) - Date.parse(a.date),
    )[0];
    if (latest) return latest.title;
  }
  return goal.updated;
}

export function goalRank(goal: GoalListGoal) {
  return goal.finished
    ? goalHealthOrder.length
    : goalHealthOrder.indexOf(goal.health ?? "On track");
}

function sortDueKey(goal: GoalListGoal, reference: string): number {
  if (goal.period) return Number.POSITIVE_INFINITY;
  const canonical = goalDate(goal.due, reference);
  return canonical ? Date.parse(canonical) : Number.POSITIVE_INFINITY;
}

export function sortGoals(
  goals: readonly GoalListGoal[],
  {
    readerId,
    today,
    reference,
    sort,
    compare,
  }: {
    readerId: string;
    today: string;
    reference: string;
    sort: "urgency" | "deadline";
    compare: (a: string, b: string) => number;
  },
): GoalListGoal[] {
  return [...goals].sort((first, second) => {
    if (first.finished && second.finished) {
      const byDate = compare(second.finishedOn ?? "", first.finishedOn ?? "");
      if (byDate !== 0) return byDate;
      return compare(first.id, second.id);
    }
    if (first.finished || second.finished) return first.finished ? 1 : -1;

    if (sort === "urgency") {
      const rankDiff =
        goalUrgencyRank(first, readerId, today, reference) -
        goalUrgencyRank(second, readerId, today, reference);
      if (rankDiff !== 0) return rankDiff;
    }

    const dueDiff =
      sortDueKey(first, reference) - sortDueKey(second, reference);
    if (dueDiff !== 0) return dueDiff;

    const titleDiff = compare(first.title, second.title);
    if (titleDiff !== 0) return titleDiff;

    return compare(first.id, second.id);
  });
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
