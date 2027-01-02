import { formats } from "@lorebay/ui/format";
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
import { oneOf, pageNumber, type Search, words } from "./query-values";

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
  state?: readonly GoalFilterState[];
  health?: readonly GoalHealthValue[];
  owner?: readonly string[];
  order?: GoalOrder;
  page: number;
  new?: "1";
}

function listOf<T extends string>(
  raw: Search[string],
  allowed?: readonly T[],
): T[] | undefined {
  const values = Array.isArray(raw) ? raw : raw === undefined ? [] : [raw];
  const kept = values.flatMap((item) => {
    const cleaned = allowed ? oneOf(item, allowed) : words(item);
    return cleaned !== undefined ? [cleaned as T] : [];
  });
  return kept.length ? [...new Set(kept)] : undefined;
}

export const goalsQuery = (search: Search): GoalsQuery => ({
  q: words(search.q),
  view: oneOf(search.view, goalViews),
  state: listOf(search.state, goalFilterStates),
  health: listOf(search.health, goalHealthValues),
  owner: listOf(search.owner),
  order: oneOf(search.order, goalOrders),
  page: pageNumber(search.page),
  new: oneOf(search.new, ["1"]),
});

export function goalsSearch(query: GoalsQuery): URLSearchParams {
  const params = new URLSearchParams();
  if (query.q !== undefined) params.set("q", query.q);
  if (query.view !== undefined) params.set("view", query.view);
  for (const v of query.state ?? []) params.append("state", v);
  for (const v of query.health ?? []) params.append("health", v);
  for (const v of query.owner ?? []) params.append("owner", v);
  if (query.order !== undefined) params.set("order", query.order);
  if (query.page > 1) params.set("page", String(query.page));
  if (query.new === "1") params.set("new", "1");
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

function mapValues<T extends string>(
  values: readonly string[] | undefined,
  map: Record<string, T>,
) {
  const out = (values ?? []).flatMap((v) =>
    Object.hasOwn(map, v) ? [map[v] as T] : [],
  );
  return out.length ? [...new Set(out)] : undefined;
}

export function toGoalListAddress(query: GoalsQuery): GoalListAddress {
  const filters: Record<string, string[]> = {};
  const preset = query.view ? viewPreset[query.view] : undefined;
  if (preset) filters.view = [preset];
  if (query.state?.length)
    filters.state = query.state.map((s) => stateLabel[s]);
  if (query.health?.length)
    filters.health = query.health.map((h) => healthLabel[h]);
  if (query.owner?.length) filters.owner = [...query.owner];
  // URL `order` supersedes saved display sort until GoalSummary carries `due`.
  return {
    query: query.q ?? "",
    filters,
    sort: query.order === "deadline" ? "deadline" : "urgency",
    page: Math.max(0, query.page - 1),
  };
}

export function fromGoalListAddress(address: GoalListAddress): GoalsQuery {
  const v = address.filters.view?.at(-1);
  const owners = address.filters.owner?.filter(Boolean);
  return {
    q: address.query.trim() || undefined,
    view: v && Object.hasOwn(presetView, v) ? presetView[v] : undefined,
    state: mapValues(address.filters.state, labelState),
    health: mapValues(address.filters.health, labelHealth),
    owner: owners?.length ? [...new Set(owners)] : undefined,
    order: address.sort === "deadline" ? "deadline" : undefined,
    page: Math.max(1, address.page + 1),
  };
}

const periodOutcome = {
  held: "held",
  failed: "failed",
  update_missing: "missing",
} as const;

function standingFields(standing: GoalSummary["standing"], locale: string) {
  if (!standing) return {};
  const { current } = standing;
  return {
    period: standing.period,
    // The server sends the newest first; the row draws the oldest first.
    periods: standing.periods
      .map(({ number, result }) => ({
        id: String(number),
        label: String(number),
        outcome: periodOutcome[result],
      }))
      .reverse(),
    periodEnds: current
      ? formats(locale, current.zone).isoDay(current.due_at)
      : undefined,
  };
}

export function projectGoalSummary(
  summary: GoalSummary,
  scope: SceneNavigation,
  webBase: string,
  locale: string,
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
    ...standingFields(summary.standing, locale),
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
    Exclude<
      keyof GoalSetupServerErrors,
      | "targets"
      | "check"
      | "checkErrors"
      | "proofErrors"
      | "deciderErrors"
      | "checksGroup"
    >
  >
> = {
  title: "name",
  outcome: "outcome",
  constraints: "constraints",
  due: "due",
  period: "period",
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

function appendIndexed(
  map: Partial<Record<number, string>>,
  idx: number,
  detail: string,
) {
  map[idx] = map[idx] ? `${map[idx]} ${detail}` : detail;
}

export function mapGoalSetupRefusal(result: {
  code: string;
  detail?: string;
  fieldErrors?: readonly WebApiFieldError[];
}): {
  serverErrors: GoalSetupServerErrors;
  submitError?: string;
} {
  const serverErrors: GoalSetupServerErrors = {};
  const unmapped: string[] = [];
  const checkMessages: string[] = [];
  const checkErrors: Partial<Record<number, string>> = {};
  const proofErrors: Partial<Record<number, string>> = {};
  const deciderErrors: Partial<Record<number, string>> = {};
  const targets: Partial<Record<number, string>> = {};
  for (const error of result.fieldErrors ?? []) {
    const key = Object.hasOwn(fieldKey, error.field)
      ? fieldKey[error.field]
      : undefined;
    const indexedCheck = /^checks\.(\d+)(?:\.(.+))?$/u.exec(error.field);
    if (indexedCheck) {
      const idx = Number(indexedCheck[1]);
      const sub = indexedCheck[2] ?? "";
      if (sub === "evidence_needed")
        appendIndexed(proofErrors, idx, error.detail);
      else if (sub === "decider")
        appendIndexed(deciderErrors, idx, error.detail);
      else if (sub === "target" || sub.startsWith("target."))
        appendIndexed(targets, idx, error.detail);
      else appendIndexed(checkErrors, idx, error.detail);
    } else if (error.field === "checks" || error.field.startsWith("checks."))
      checkMessages.push(error.detail);
    else if (key) serverErrors[key] = error.detail;
    else unmapped.push(error.detail);
  }
  if (
    (result.code === "goal.unit_mismatch" ||
      result.code === "goal.decider_not_allowed") &&
    result.detail
  )
    checkMessages.push(result.detail);
  else if (result.code === "goal.offer_not_allowed" && result.detail)
    serverErrors.offer = result.detail;
  if (Object.keys(checkErrors).length) serverErrors.checkErrors = checkErrors;
  if (Object.keys(proofErrors).length) serverErrors.proofErrors = proofErrors;
  if (Object.keys(deciderErrors).length)
    serverErrors.deciderErrors = deciderErrors;
  if (Object.keys(targets).length) serverErrors.targets = targets;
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

export function remapCheckServerErrors(
  errors: GoalSetupServerErrors,
  draftIndices: readonly number[],
  formKeys: readonly number[],
): GoalSetupServerErrors {
  const remapByDraft = (map?: Partial<Record<number, string>>) => {
    if (!map) return undefined;
    const out: Partial<Record<number, string>> = {};
    for (const [k, v] of Object.entries(map)) {
      const target = draftIndices[Number(k)];
      if (target !== undefined && v) out[target] = v;
    }
    return Object.keys(out).length ? out : undefined;
  };
  const remapByKey = (map?: Partial<Record<number, string>>) => {
    if (!map) return undefined;
    const out: Partial<Record<number, string>> = {};
    for (const [k, v] of Object.entries(map)) {
      const target = formKeys[Number(k)];
      if (target !== undefined && v) out[target] = v;
    }
    return Object.keys(out).length ? out : undefined;
  };
  return {
    ...errors,
    checkErrors: remapByDraft(errors.checkErrors),
    proofErrors: remapByKey(errors.proofErrors),
    deciderErrors: remapByKey(errors.deciderErrors),
    targets: remapByKey(errors.targets),
  };
}
