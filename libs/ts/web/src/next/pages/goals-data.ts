import type { DirectorySpace } from "@lorebay/ui/space-card";
import type { GoalSummary } from "../../api/goals";
import type { WebApiFieldError } from "../../server/caller";
import {
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import type {
  GoalHealth,
  GoalListGoal,
} from "../../views/spaces/goals/goals-list/goals-list-model";
import type { GoalListAddress } from "../../views/spaces/goals/goals-list/goals-list-view";
import type { GoalSetupServerErrors } from "../../views/spaces/goals/new-goal/goal-setup-view";
import { oneOf, type Search, words } from "./query-values";

export const goalViews = [
  "active",
  "waiting",
  "mine",
  "repeating",
  "finished",
] as const;
export const goalFilterStates = [
  "active",
  "achieved",
  "dropped",
  "proposed",
] as const;
export const goalHealthValues = [
  "off_track",
  "blocked_goal",
  "at_risk",
  "update_missing",
  "on_track",
  "proposed",
] as const;
export const goalOrders = ["health", "deadline"] as const;

export type GoalView = (typeof goalViews)[number];
export type GoalFilterState = (typeof goalFilterStates)[number];
export type GoalHealthValue = (typeof goalHealthValues)[number];
export type GoalOrder = (typeof goalOrders)[number];

export interface GoalsQuery {
  q?: string;
  view?: GoalView;
  state?: GoalFilterState;
  health?: GoalHealthValue;
  owner?: string;
  order?: GoalOrder;
  new?: "1";
}

export const goalsQuery = (search: Search): GoalsQuery => ({
  q: words(search.q),
  view: oneOf(search.view, goalViews),
  state: oneOf(search.state, goalFilterStates),
  health: oneOf(search.health, goalHealthValues),
  owner: words(search.owner),
  order: oneOf(search.order, goalOrders),
  new: oneOf(search.new, ["1"]),
});

export function goalsSearch(query: GoalsQuery): URLSearchParams {
  const params = new URLSearchParams();
  for (const [k, v] of Object.entries(query))
    if (v !== undefined) params.set(k, String(v));
  return params;
}

const flip = <K extends string, V extends string>(rec: Record<K, V>) =>
  Object.fromEntries(Object.entries(rec).map(([k, v]) => [v, k])) as Record<
    V,
    K
  >;

const viewPreset: Partial<Record<GoalView, string>> = {
  waiting: "Waiting on people",
  mine: "Mine",
  repeating: "Repeating",
  finished: "Finished",
};
const presetView = flip(
  viewPreset as Record<Exclude<GoalView, "active">, string>,
);
const stateLabel: Record<GoalFilterState, string> = {
  active: "Active",
  achieved: "Achieved",
  dropped: "Dropped",
  proposed: "Proposed",
};
const labelState = flip(stateLabel);
const healthLabel: Record<GoalHealthValue, GoalHealth> = {
  off_track: "Off track",
  blocked_goal: "Blocked goal",
  at_risk: "At risk",
  update_missing: "Update missing",
  on_track: "On track",
  proposed: "Proposed",
};
const labelHealth = flip(healthLabel);

export function toGoalListAddress(query: GoalsQuery): GoalListAddress {
  const filters: Record<string, string[]> = {};
  const preset = query.view ? viewPreset[query.view] : undefined;
  if (preset) filters.view = [preset];
  if (query.state) filters.state = [stateLabel[query.state]];
  if (query.health) filters.health = [healthLabel[query.health]];
  if (query.owner) filters.owner = [query.owner];
  return {
    query: query.q ?? "",
    filters,
    sort: query.order === "deadline" ? "deadline" : "urgency",
    page: 0,
  };
}

export function fromGoalListAddress(address: GoalListAddress): GoalsQuery {
  const v = address.filters.view?.at(-1);
  const s = address.filters.state?.at(-1);
  const h = address.filters.health?.at(-1);
  const o = address.filters.owner?.at(-1);
  return {
    q: address.query.trim() || undefined,
    view: v && Object.hasOwn(presetView, v) ? presetView[v] : undefined,
    state: s && Object.hasOwn(labelState, s) ? labelState[s] : undefined,
    health:
      h && Object.hasOwn(labelHealth, h)
        ? labelHealth[h as GoalHealth]
        : undefined,
    owner: o || undefined,
    order: address.sort === "deadline" ? "deadline" : undefined,
  };
}

export const goalHealthStates = {
  off_track: "off",
  blocked_goal: "blocked",
  at_risk: "risk",
  update_missing: "missing",
  on_track: "on",
  proposed: "proposed",
} as const;

type DirectoryHealth = DirectorySpace["goals"][number];

const directoryHealth: Record<GoalHealthValue, DirectoryHealth> = {
  off_track: "off-track",
  blocked_goal: "blocked",
  at_risk: "at-risk",
  update_missing: "update-missing",
  on_track: "on-track",
  proposed: "proposed",
};

export function goalHealthForDirectory(items: readonly GoalSummary[]) {
  const goals: DirectoryHealth[] = [];
  let goalCount = 0;
  for (const item of items) {
    if (item.state !== "active" && item.state !== "proposed") continue;
    goalCount += 1;
    if (item.state === "proposed") goals.push("proposed");
    else if (item.health.health)
      goals.push(directoryHealth[item.health.health]);
  }
  return { goals, goalCount };
}

export function projectGoalSummary(
  summary: GoalSummary,
  scope: SceneNavigation,
  webBase: string,
): GoalListGoal {
  const finished =
    summary.state === "achieved"
      ? "Achieved"
      : summary.state === "dropped"
        ? "Dropped"
        : undefined;
  const health =
    summary.state === "proposed"
      ? "Proposed"
      : summary.health.health
        ? healthLabel[summary.health.health]
        : undefined;
  return {
    id: summary.id,
    spaceId: summary.space.id,
    key: summary.key,
    href: sceneRouteHref(webBase, scope, "goal", summary.key) ?? "",
    title: summary.title,
    owner: summary.owner.name,
    ownerId: summary.owner.id,
    reason: summary.health.reason,
    checks: [],
    kind: summary.kind,
    checksSummary: summary.checks_passed,
    awaitingConfirmation: Boolean(
      summary.confirmation && "label" in summary.confirmation,
    ),
    health,
    finished,
    finishedOn: summary.finished?.at,
    updated: summary.update_age ?? undefined,
    agent: summary.pursuer
      ? {
          id: summary.pursuer.agent.id,
          name: summary.pursuer.agent.name,
          harness: summary.pursuer.agent.vendor,
          sponsor: summary.pursuer.sponsor.name,
        }
      : undefined,
  };
}

export const cadenceToApi: Readonly<
  Record<string, "daily" | "weekly" | "two_weeks" | "monthly">
> = {
  Daily: "daily",
  Weekly: "weekly",
  "Every two weeks": "two_weeks",
  Monthly: "monthly",
};

export async function walkGoalsPage<
  T extends { items: GoalSummary[]; next_cursor: string | null },
>(
  read: (cursor?: string) => Promise<T>,
): Promise<{ items: GoalSummary[]; first: T }> {
  const first = await read(undefined);
  const items = [...first.items];
  let cursor = first.next_cursor ?? undefined;
  while (cursor) {
    const page = await read(cursor);
    items.push(...page.items);
    const next = page.next_cursor ?? undefined;
    if (next === cursor) break;
    cursor = next;
  }
  return { items, first };
}

const fieldKey: Readonly<
  Record<
    string,
    Exclude<keyof GoalSetupServerErrors, "targets" | "check" | "checksGroup">
  >
> = {
  title: "name",
  outcome: "outcome",
  constraints: "constraints",
  due: "due",
  cadence: "cadence",
  budget: "budget",
  "budget.amount": "budget",
  "budget.words": "budget",
  "budget.unit": "budgetUnit",
  gates: "gate",
  "gates.wording": "gate",
  "gates.person": "gateApprover",
  offer_to: "offer",
};

export function mapGoalSetupRefusal(
  result: {
    code: string;
    detail?: string;
    fieldErrors?: readonly WebApiFieldError[];
  },
  checkCount: number,
): { serverErrors: GoalSetupServerErrors; submitError?: string } {
  const serverErrors: GoalSetupServerErrors = {};
  const unmapped: string[] = [];
  const checkMessages: string[] = [];
  const addCheck = (detail: string) => {
    checkMessages.push(detail);
    if (checkCount === 1) serverErrors.check = detail;
  };
  for (const error of result.fieldErrors ?? []) {
    const mappedKey = Object.hasOwn(fieldKey, error.field)
      ? fieldKey[error.field]
      : undefined;
    if (error.field === "checks" || error.field.startsWith("checks."))
      addCheck(error.detail);
    else if (mappedKey) serverErrors[mappedKey] = error.detail;
    else unmapped.push(error.detail);
  }
  if (
    (result.code === "goal.unit_mismatch" ||
      result.code === "goal.decider_not_allowed") &&
    result.detail
  )
    addCheck(result.detail);
  else if (result.code === "goal.offer_not_allowed" && result.detail)
    serverErrors.offer = result.detail;
  if (checkMessages.length) serverErrors.checksGroup = checkMessages.join(" ");
  const hasFieldError = Object.values(serverErrors).some(Boolean);
  return {
    serverErrors,
    submitError: unmapped.length
      ? unmapped.join(" ")
      : !hasFieldError
        ? result.detail
        : undefined,
  };
}
