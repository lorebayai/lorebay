import { z } from "zod";
import type { ProposalDecision } from "./proposal-decision";

const id = z.uuidv7();
const positive = z.int().positive();
const time = z.iso.datetime();
const lines = z.array(z.string());
const named = z.object({ id, name: z.string() });
const keyed = z.object({ id, key: z.string() });
export const reviewEvidence = z.object({
  label: z.string(),
  href: z.string().nullable(),
  attached: z.string().nullable(),
});
export type ReviewEvidence = z.output<typeof reviewEvidence>;

export const vendor = z.object({
  code: z.string().optional(),
  name: z.string(),
  strength: z.enum(["verified", "declared", "self_described"]).optional(),
});
const linked = keyed.extend({ short_link: z.string().nullable() });

const verifiedOutcome = z.object({
  pass: z.boolean(),
  by: named.extend({ kind: z.enum(["person", "agent"]) }),
  evidence: reviewEvidence.nullable(),
  note: z.string().nullable(),
  at: time,
  independent: z.boolean(),
});
const verified = z.object({
  key: z.string(),
  what: z.string(),
  outcome: z.string(),
  evidence: reviewEvidence.nullable(),
  outcomes: z.array(verifiedOutcome),
  state: z.enum(["failed", "checked", "claimed_pass", "not_run"]),
  checkpoint: id.optional(),
});
const resultFile = z.object({
  id: z.string().min(1),
  key: z.string(),
  short_link: z.string().optional(),
  name: z.string(),
  kind: z.string(),
  role: z.enum(["requested", "supporting", "link"]),
  hidden: lines,
  cant_open_notice: z.string().optional(),
  tombstone: z.string().optional(),
  tombstone_code: z.string().optional(),
  tombstone_values: z.record(z.string(), z.unknown()).optional(),
});
const taskResult = z.object({
  version: positive,
  headline: z.string(),
  deliverables: z.array(resultFile),
  decisions: z.array(z.object({ text: z.string(), checkpoint: id.optional() })),
  verified: z.array(verified),
  open: z.array(
    z.object({
      text: z.string(),
      checkpoint: id.optional(),
      passage: reviewEvidence.optional(),
    }),
  ),
  next: z.string(),
  confidence: z
    .object({
      level: z.enum(["high", "medium", "low"]),
      reason: z.string(),
    })
    .optional(),
});
export const taskReview = z.object({
  agent_active: z.boolean().optional(),
  sponsor_can_rework: z.boolean().optional(),
  agent: named,
  result: taskResult,
  verified_count: z.string(),
  related_tasks: z.array(
    z.object({
      task_id: z.string(),
      key: z.string(),
      title: z.string(),
      review: z.enum([
        "unreviewed",
        "accepted",
        "changes_requested",
        "declined",
      ]),
    }),
  ),
});

const tooLarge = z.object({
  too_large: z.object({ size: z.int().nonnegative(), budget: positive }),
});
const body = z.union([z.string(), tooLarge]);
const entryAfter = z.object({
  path: z.string(),
  name: z.string(),
  summary: z.string(),
  body,
  rule: z.boolean(),
  files: z.array(linked.extend({ name: z.string() })),
});
export const changedFiles = z
  .array(linked.extend({ name: z.string() }))
  .optional();
const knowledgeChange = z.object({
  hash: z.string(),
  entry: entryAfter.nullable(),
  difference: z.union([lines, tooLarge]),
});
export const requestKnowledgeReview = z.object({
  id,
  title: z.string(),
  placement: z.string(),
  effects: lines,
  change: knowledgeChange,
});

const proposer = z.discriminatedUnion("kind", [
  named.extend({ kind: z.literal("agent"), vendor: vendor.optional() }),
  named.extend({ kind: z.literal("person") }),
  z.object({ kind: z.literal("lorebay") }),
]);
export const knowledgeProposalReview = requestKnowledgeReview
  .extend({
    request: linked,
    entry: linked.extend({ path: z.string() }),
    proposed_by: z.intersection(proposer, z.object({ for: named, at: time })),
    revised_at: time.optional(),
    rationale: z.string().nullable(),
    written_for: positive.nullable(),
    state: z.enum([
      "open",
      "approved",
      "declined",
      "withdrawn",
      "dismissed",
      "stale",
    ]),
    out_of_date: z.boolean(),
    rule_change: z.boolean(),
    viewed: z.boolean(),
    // The page sets these for its reader; the server does not send them.
    /** The text is the reader's own held edit of the proposal. */
    edited: z.boolean().optional(),
    mine: z.enum(["person", "agent"]).optional(),
    mayTakeBack: z.boolean().optional(),
    leftToAdmin: z.boolean().optional(),
    /** Set on a pending change that the proposals list keeps from this reader. */
    unlisted: z.enum(["rule", "viewer"]).optional(),
    /** A reversal that no longer fits, which can only be dismissed. */
    unfit: z.boolean().optional(),
    similar: lines.optional(),
    before: z
      .object({
        name: z.string(),
        path: z.string(),
        summary: z.string(),
        rule: z.boolean(),
      })
      .nullable(),
    change: knowledgeChange.extend({
      folder: lines,
      text_changed: z.boolean(),
      attached: changedFiles,
      removed: changedFiles,
    }),
  })
  .refine(
    ({ written_for, out_of_date, similar }) =>
      (!out_of_date || written_for !== null) &&
      (similar === undefined || written_for === null),
  );

export type KnowledgeReview = z.output<typeof knowledgeProposalReview>;

const quoted = z.object({ quoted: z.string(), by: named });
export const goalText = z.object({
  parts: z.array(z.union([quoted, z.object({ inferred: z.string() })])),
});
export type GoalText = z.output<typeof goalText>;
const period = z.enum(["day", "week", "two_weeks", "month"]);
const goalCheckState = z.enum([
  "passed",
  "failed",
  "claimed_pass",
  "not_checked",
]);
const goalCheckKind = z.enum(["judgment", "pass_fail", "target"]);
export const goalTerms = z.object({
  version: positive,
  outcome: goalText,
  constraints: goalText.nullable(),
  checks: z
    .array(
      z.object({
        id,
        key: z.string(),
        wording: goalText,
        evidence_needed: goalText.nullable(),
        kind: goalCheckKind.optional(),
        target: z
          .object({
            name: z.string(),
            direction: z.enum(["at_least", "at_most"]),
            target: z.number(),
            baseline: z.number(),
            unit: z.string(),
          })
          .nullable(),
        decider: z
          .object({
            id: id.optional(),
            name: z.string(),
            in_place: z.object({ words: z.string() }).nullable(),
          })
          .nullable(),
      }),
    )
    .min(1),
  deadline: z.iso.date().nullish(),
  period: period.nullish(),
  cadence: z.enum([
    "daily",
    "weekly",
    "monthly",
    "day",
    "week",
    "two_weeks",
    "month",
  ]),
  budget: z
    .object({
      amount: z.number().nonnegative(),
      unit: z.string(),
      words: goalText,
    })
    .nullable(),
  gates: z.array(z.object({ id, wording: goalText, person: named })),
});

export const goalChangeTerms = goalTerms.extend({
  checks: z
    .array(
      goalTerms.shape.checks.element.extend({
        state: goalCheckState,
      }),
    )
    .min(1),
});

export type GoalEditMember = { id: string; name: string };

export type GoalEditCheckSource = {
  id: string;
  key: string;
  wording: string;
  evidenceNeeded: string;
  kind: "judgment" | "pass_fail" | "target";
  target: {
    name: string;
    unit: string;
    direction: "at_least" | "at_most";
    baseline: number;
    target: number;
  } | null;
  deciderId: string | null;
};

export type GoalEditGateSource = {
  id: string;
  wording: string;
  personId: string;
};

export type GoalEditSource = {
  title: string;
  outcome: string;
  constraints: string;
  deadline: string;
  period: string | null;
  cadence: string;
  budget: { amount: number; unit: string; words: string } | null;
  checks: GoalEditCheckSource[];
  gates: GoalEditGateSource[];
};

export function goalTextPlain(text: GoalText | null | undefined): string {
  if (!text) return "";
  return text.parts
    .map((part) => ("quoted" in part ? part.quoted : part.inferred).trim())
    .filter(Boolean)
    .join(" ");
}

export function goalEditSourceFromTerms(
  title: string,
  terms: z.output<typeof goalTerms>,
): GoalEditSource {
  return {
    title,
    outcome: goalTextPlain(terms.outcome),
    constraints: goalTextPlain(terms.constraints),
    deadline: terms.deadline ?? "",
    period: terms.period ?? null,
    cadence: terms.cadence,
    budget: terms.budget
      ? {
          amount: terms.budget.amount,
          unit: terms.budget.unit,
          words: goalTextPlain(terms.budget.words),
        }
      : null,
    checks: terms.checks.map((check) => ({
      id: check.id,
      key: check.key,
      wording: goalTextPlain(check.wording),
      evidenceNeeded: goalTextPlain(check.evidence_needed),
      kind:
        check.kind ??
        (check.target ? "target" : check.decider ? "judgment" : "pass_fail"),
      target: check.target
        ? {
            name: check.target.name,
            unit: check.target.unit,
            direction: check.target.direction,
            baseline: check.target.baseline,
            target: check.target.target,
          }
        : null,
      deciderId: check.decider?.id ?? null,
    })),
    gates: terms.gates.map((gate) => ({
      id: gate.id,
      wording: goalTextPlain(gate.wording),
      personId: gate.person.id,
    })),
  };
}

const termValue = z.union([goalText, z.string(), z.null()]);
const selectedGoalChange = z.object({
  id,
  title: z.string(),
  proposed_by: z.object({
    agent: named.extend({ vendor: vendor.optional() }),
    for: named,
    at: time,
  }),
  version: positive,
  rationale: z.string(),
  fields: z.array(
    z.object({
      field: z.string(),
      before: termValue,
      after: termValue,
      tag: z.string().nullable(),
    }),
  ),
  effects: lines,
  preview: z.object({
    health: z
      .enum([
        "off_track",
        "blocked_goal",
        "at_risk",
        "update_missing",
        "on_track",
        "proposed",
      ])
      .nullable(),
    reason: z.string(),
    checks: z.array(
      z.object({
        id: id.optional(),
        key: z.string(),
        state: z.enum(["passed", "failed", "claimed_pass", "not_checked"]),
      }),
    ),
  }),
});

export const requestGoalChange = z.object({
  id,
  target: z.object({ kind: z.literal("goal"), id, key: z.string() }),
  base_version: positive,
  rationale: z.string(),
  difference: lines,
  effects: lines,
  preview: selectedGoalChange.shape.preview.omit({ checks: true }).nullable(),
  goal: z
    .object({
      id,
      title: z.string().optional(),
      terms: goalChangeTerms,
    })
    .optional(),
});

export const requestClosedGoalChange = z.object({
  id,
  target: z.object({ kind: z.literal("goal"), id, key: z.string() }),
  base_version: positive,
  rationale: z.string(),
  difference: lines,
  effects: lines.nullish(),
  preview: selectedGoalChange.shape.preview.omit({ checks: true }).nullish(),
  goal: z
    .object({
      id,
      title: z.string().optional(),
      terms: goalChangeTerms,
    })
    .optional(),
});

export const requestGoalProposal = z.object({
  id,
  target: z.object({ kind: z.literal("goal"), id, key: z.string() }),
  difference: lines.default([]),
  goal: z.object({
    id,
    title: z.string().optional(),
    owner: named,
    terms: goalTerms,
  }),
});

const newGoalBudget = z.strictObject({
  amount: z.number(),
  unit: z.string(),
  words: z.string().nullable(),
});

const newGoalTarget = z.strictObject({
  name: z.string(),
  unit: z.string(),
  direction: z.enum(["at_least", "at_most"]),
  baseline: z.number(),
  baseline_unit: z.string().nullable(),
  target: z.number(),
});

const goalCheckChange = z.strictObject({
  check: z.string().nullish(),
  wording: z.string().nullish(),
  evidence_needed: z.string().nullable().optional(),
  kind: z.enum(["judgment", "pass_fail", "target"]).nullish(),
  target: newGoalTarget.nullish(),
  decider: z.string().nullish(),
});

const goalGateChanges = z.strictObject({
  add: z.strictObject({ wording: z.string(), person: z.string() }).nullish(),
  edit: z
    .strictObject({
      gate: z.string(),
      wording: z.string().nullish(),
      person: z.string().nullish(),
    })
    .nullish(),
  remove: z.string().nullish(),
});

export const goalEdits = z.strictObject({
  title: z.string().nullish(),
  outcome: z.string().nullish(),
  constraints: z.string().nullable().optional(),
  due: z.string().nullish(),
  cadence: z.string().nullish(),
  budget: newGoalBudget.nullable().optional(),
  checks: z.array(goalCheckChange).optional(),
  remove: z.array(z.string()).optional(),
  gates: goalGateChanges.nullish(),
});

export type GoalEdits = z.output<typeof goalEdits>;

export const stepUpEditReview = z.object({
  title: z.string().optional(),
  difference: lines,
  effects: lines,
  preview: selectedGoalChange.shape.preview
    .omit({ checks: true })
    .extend({
      stated: z.string().nullable().optional(),
      fired: z.array(z.unknown()).optional(),
      history: z.array(z.unknown()).optional(),
    })
    .nullable(),
  terms: goalChangeTerms.optional(),
  requires_step_up: z.boolean(),
  edit_hash: z.string().min(1).nullable(),
});

export type StepUpEditReview = z.output<typeof stepUpEditReview>;

export const stepUpEdit = goalEdits
  .extend({
    request: z.string().nullable().optional(),
    version: positive,
    quote: z.string().nullable().optional(),
    review: stepUpEditReview,
  })
  .loose();

type SelectedGoalChange = z.output<typeof selectedGoalChange>;
type GoalTermField = SelectedGoalChange["fields"][number];
type ComparableGoalTerms = Pick<
  z.output<typeof goalTerms>,
  | "deadline"
  | "period"
  | "cadence"
  | "outcome"
  | "constraints"
  | "budget"
  | "gates"
> & {
  checks: readonly Pick<
    z.output<typeof goalTerms>["checks"][number],
    "id" | "key" | "wording" | "evidence_needed" | "kind" | "target" | "decider"
  >[];
};

function sameGoalText(
  left: GoalText | null | undefined,
  right: GoalText | null | undefined,
): boolean {
  return goalTextPlain(left) === goalTextPlain(right);
}

function sameGates(
  current: ComparableGoalTerms["gates"],
  proposed: ComparableGoalTerms["gates"],
): boolean {
  if (current.length !== proposed.length) return false;
  const byId = new Map(current.map((gate) => [gate.id, gate]));
  return proposed.every((gate) => {
    const before = byId.get(gate.id);
    return (
      before !== undefined &&
      before.person.id === gate.person.id &&
      sameGoalText(before.wording, gate.wording)
    );
  });
}

function sameCheckMetadata(
  before: ComparableGoalTerms["checks"][number],
  after: ComparableGoalTerms["checks"][number],
): boolean {
  if ((before.kind ?? null) !== (after.kind ?? null)) return false;
  if (!sameGoalText(before.evidence_needed, after.evidence_needed))
    return false;
  if (JSON.stringify(before.target) !== JSON.stringify(after.target))
    return false;
  return (
    (before.decider?.id ?? null) === (after.decider?.id ?? null) &&
    (before.decider?.name ?? null) === (after.decider?.name ?? null) &&
    (before.decider?.in_place?.words ?? null) ===
      (after.decider?.in_place?.words ?? null)
  );
}

/** Projects structured term differences when every changed field can be shown without losing detail. */
export function diffGoalTerms(
  current: ComparableGoalTerms | null | undefined,
  proposed: ComparableGoalTerms | null | undefined,
): GoalTermField[] | undefined {
  if (!current || !proposed) return undefined;
  if (!sameGates(current.gates, proposed.gates)) return undefined;
  const fields: GoalTermField[] = [];
  if ((current.deadline ?? null) !== (proposed.deadline ?? null)) {
    fields.push({
      field: "Deadline",
      before: current.deadline ?? null,
      after: proposed.deadline ?? null,
      tag: null,
    });
  }
  if ((current.period ?? null) !== (proposed.period ?? null)) {
    fields.push({
      field: "Period",
      before: current.period ?? null,
      after: proposed.period ?? null,
      tag: null,
    });
  }
  if (current.cadence !== proposed.cadence) {
    fields.push({
      field: "Cadence",
      before: current.cadence,
      after: proposed.cadence,
      tag: null,
    });
  }
  if (!sameGoalText(current.outcome, proposed.outcome)) {
    fields.push({
      field: "Outcome",
      before: current.outcome,
      after: proposed.outcome,
      tag: null,
    });
  }
  if (!sameGoalText(current.constraints, proposed.constraints)) {
    fields.push({
      field: "Constraints",
      before: current.constraints,
      after: proposed.constraints,
      tag: null,
    });
  }
  const currentBudgetWords = goalTextPlain(current.budget?.words);
  const proposedBudgetWords = goalTextPlain(proposed.budget?.words);
  if (currentBudgetWords !== proposedBudgetWords) return undefined;
  const currentBudget = current.budget
    ? `${String(current.budget.amount)}:${current.budget.unit}`
    : "";
  const proposedBudget = proposed.budget
    ? `${String(proposed.budget.amount)}:${proposed.budget.unit}`
    : "";
  if (currentBudget !== proposedBudget) {
    fields.push({
      field: "Budget",
      before: current.budget
        ? `${String(current.budget.amount)} ${current.budget.unit}`
        : null,
      after: proposed.budget
        ? `${String(proposed.budget.amount)} ${proposed.budget.unit}`
        : null,
      tag: null,
    });
  }
  const currentChecks = new Map(
    current.checks.map((check) => [check.id, check]),
  );
  const seen = new Set<string>();
  for (const after of proposed.checks) {
    const token = after.id;
    seen.add(token);
    const before = currentChecks.get(token);
    if (before && !sameCheckMetadata(before, after)) return undefined;
    if (!before || !sameGoalText(before.wording, after.wording)) {
      if (!before && (after.target || after.decider || after.evidence_needed))
        return undefined;
      fields.push({
        field: "Checks",
        before: before?.wording ?? null,
        after: after.wording,
        tag: null,
      });
    }
  }
  for (const [token, before] of currentChecks) {
    if (!seen.has(token)) {
      fields.push({
        field: "Checks",
        before: before.wording,
        after: null,
        tag: null,
      });
    }
  }
  return fields.length ? fields : undefined;
}

type InboxGoalChange = Omit<
  SelectedGoalChange,
  "fields" | "proposed_by" | "preview"
> & {
  termsVersion: number;
  difference: string[];
  fields?: SelectedGoalChange["fields"];
  proposed_by?: SelectedGoalChange["proposed_by"];
  preview: SelectedGoalChange["preview"] | null;
  freshSignIn: boolean;
};

export type DecisionReview =
  | { kind: "result"; task: z.output<typeof taskReview> }
  | {
      kind: "knowledge";
      proposals: (KnowledgeReview & {
        complete: boolean;
        previousBody?: string;
        decidedBy?: string;
        takenBackBy?: string;
        rejectReason?: string;
        decision?: ProposalDecision;
      })[];
      entries?: Readonly<
        Record<string, { readonly href: string; readonly title: string }>
      >;
    }
  | {
      kind: "goal";
      change: SelectedGoalChange | InboxGoalChange;
    }
  | {
      kind: "goal-terms";
      owner: z.output<typeof named>;
      terms: z.output<typeof goalTerms>;
    };
