import type {
  GoalEditCheckSource,
  GoalEditSource,
  GoalEdits,
} from "../../../../api/decision-review";

export const CADENCE_OPTIONS = [
  "daily",
  "weekly",
  "two_weeks",
  "monthly",
] as const;

export type GoalEditCheckDraft = {
  localId: string;
  existingId: string | null;
  wording: string;
  evidenceNeeded: string;
  kind: "pass_fail" | "target" | "judgment";
  target: {
    name: string;
    unit: string;
    direction: "at_least" | "at_most";
    baseline: string;
    target: string;
  };
  deciderId: string;
  removed: boolean;
};

export type GoalEditGateDraft = {
  localId: string;
  existingId: string | null;
  wording: string;
  personId: string;
  removed: boolean;
};

export type GoalEditDraft = {
  title: string;
  outcome: string;
  constraints: string;
  deadline: string;
  cadence: string;
  hasBudget: boolean;
  budgetAmount: string;
  budgetUnit: string;
  budgetWords: string;
  checks: GoalEditCheckDraft[];
  gates: GoalEditGateDraft[];
};

function checkDraftFromSource(
  check: GoalEditCheckSource,
  existingId: string | null,
  removed: boolean,
): GoalEditCheckDraft {
  return {
    localId: check.id,
    existingId,
    wording: check.wording,
    evidenceNeeded: check.evidenceNeeded,
    kind: check.kind,
    target: check.target
      ? {
          name: check.target.name,
          unit: check.target.unit,
          direction: check.target.direction,
          baseline: String(check.target.baseline),
          target: String(check.target.target),
        }
      : {
          name: "",
          unit: "",
          direction: "at_least",
          baseline: "",
          target: "",
        },
    deciderId: check.deciderId ?? "",
    removed,
  };
}

export function createGoalEditDraft(source: GoalEditSource): GoalEditDraft {
  return {
    title: source.title,
    outcome: source.outcome,
    constraints: source.constraints,
    deadline: source.deadline,
    cadence: source.cadence,
    hasBudget: source.budget !== null,
    budgetAmount: source.budget ? String(source.budget.amount) : "",
    budgetUnit: source.budget ? source.budget.unit : "",
    budgetWords: source.budget ? source.budget.words : "",
    checks: source.checks.map((check) =>
      checkDraftFromSource(check, check.id, false),
    ),
    gates: source.gates.map((gate) => ({
      localId: gate.id,
      existingId: gate.id,
      wording: gate.wording,
      personId: gate.personId,
      removed: false,
    })),
  };
}

/** Reconciles a carried server-reviewed draft back onto the unedited proposal so additions stay `existingId: null` and removals stay `removed: true`. */
export function reconcileGoalEditDraft(
  base: GoalEditSource,
  edited: GoalEditSource,
): GoalEditDraft {
  const editedChecksById = new Map(
    edited.checks.map((check) => [check.id, check]),
  );
  const baseCheckIds = new Set(base.checks.map((check) => check.id));
  const checks: GoalEditCheckDraft[] = [
    ...base.checks.map((check) => {
      const next = editedChecksById.get(check.id);
      return next
        ? checkDraftFromSource(next, check.id, false)
        : checkDraftFromSource(check, check.id, true);
    }),
    ...edited.checks
      .filter((check) => !baseCheckIds.has(check.id))
      .map((check) => checkDraftFromSource(check, null, false)),
  ];

  const editedGatesById = new Map(edited.gates.map((gate) => [gate.id, gate]));
  const baseGateIds = new Set(base.gates.map((gate) => gate.id));
  const gates: GoalEditGateDraft[] = [
    ...base.gates.map((gate) => {
      const next = editedGatesById.get(gate.id);
      return next
        ? {
            localId: gate.id,
            existingId: gate.id,
            wording: next.wording,
            personId: next.personId,
            removed: false,
          }
        : {
            localId: gate.id,
            existingId: gate.id,
            wording: gate.wording,
            personId: gate.personId,
            removed: true,
          };
    }),
    ...edited.gates
      .filter((gate) => !baseGateIds.has(gate.id))
      .map((gate) => ({
        localId: gate.id,
        existingId: null,
        wording: gate.wording,
        personId: gate.personId,
        removed: false,
      })),
  ];

  return {
    title: edited.title,
    outcome: edited.outcome,
    constraints: edited.constraints,
    deadline: edited.deadline,
    cadence: edited.cadence,
    hasBudget: edited.budget !== null,
    budgetAmount: edited.budget ? String(edited.budget.amount) : "",
    budgetUnit: edited.budget ? edited.budget.unit : "",
    budgetWords: edited.budget ? edited.budget.words : "",
    checks,
    gates,
  };
}

function parseFiniteNumber(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const value = Number(trimmed);
  return Number.isFinite(value) ? value : null;
}

export type GoalEditValidationError =
  "budgetAmount" | "targetBaseline" | "targetValue";

export function validateGoalEditDraft(
  draft: GoalEditDraft,
): GoalEditValidationError | null {
  if (draft.hasBudget) {
    const amount = parseFiniteNumber(draft.budgetAmount);
    if (amount === null || amount < 0) return "budgetAmount";
  }
  for (const check of draft.checks) {
    if (check.removed || check.kind !== "target") continue;
    if (parseFiniteNumber(check.target.baseline) === null) {
      return "targetBaseline";
    }
    if (parseFiniteNumber(check.target.target) === null) {
      return "targetValue";
    }
  }
  return null;
}

export function isGateChanged(
  source: GoalEditSource,
  gate: GoalEditGateDraft,
): boolean {
  if (!gate.existingId || gate.removed) return false;
  const base = source.gates.find((item) => item.id === gate.existingId);
  if (!base) return false;
  return (
    gate.wording.trim() !== base.wording.trim() ||
    gate.personId !== base.personId
  );
}

function isTargetSame(
  base: GoalEditCheckSource["target"],
  draft: GoalEditCheckDraft["target"],
): boolean {
  if (!base) return false;
  return (
    draft.name.trim() === base.name.trim() &&
    draft.unit.trim() === base.unit.trim() &&
    draft.direction === base.direction &&
    parseFiniteNumber(draft.baseline) === base.baseline &&
    parseFiniteNumber(draft.target) === base.target
  );
}

export function buildGoalEdits(
  source: GoalEditSource,
  draft: GoalEditDraft,
): GoalEdits {
  const edits: GoalEdits = {};
  const title = draft.title.trim();
  if (title !== source.title.trim()) edits.title = title;

  const outcome = draft.outcome.trim();
  if (outcome !== source.outcome.trim()) edits.outcome = outcome;

  const constraints = draft.constraints.trim();
  if (constraints !== source.constraints.trim()) {
    edits.constraints = constraints ? constraints : null;
  }

  if (!source.period) {
    if (draft.deadline.trim() !== source.deadline.trim()) {
      edits.due = draft.deadline.trim();
    }
    if (draft.cadence !== source.cadence) {
      edits.cadence = draft.cadence;
    }
  }

  if (!draft.hasBudget) {
    if (source.budget !== null) edits.budget = null;
  } else {
    const amount = parseFiniteNumber(draft.budgetAmount);
    const unit = draft.budgetUnit.trim();
    const words = draft.budgetWords.trim();
    const same =
      source.budget !== null &&
      amount !== null &&
      amount === source.budget.amount &&
      unit === source.budget.unit.trim() &&
      words === source.budget.words.trim();
    if (!same && amount !== null) {
      edits.budget = {
        amount,
        unit,
        words: words || null,
      };
    }
  }

  const checkChanges: NonNullable<GoalEdits["checks"]> = [];
  const remove: string[] = [];
  for (const check of draft.checks) {
    if (check.existingId) {
      if (check.removed) {
        remove.push(check.existingId);
        continue;
      }
      const base = source.checks.find((item) => item.id === check.existingId);
      if (!base) continue;
      const wording = check.wording.trim();
      const evidence = check.evidenceNeeded.trim();
      const patch: NonNullable<GoalEdits["checks"]>[number] = {
        check: check.existingId,
      };
      let changed = false;
      if (wording !== base.wording.trim()) {
        patch.wording = wording;
        changed = true;
      }
      if (evidence !== base.evidenceNeeded.trim()) {
        patch.evidence_needed = evidence ? evidence : null;
        changed = true;
      }
      if (check.kind !== base.kind) {
        patch.kind = check.kind;
        changed = true;
      }
      if (check.kind === "target") {
        const baseline = parseFiniteNumber(check.target.baseline);
        const target = parseFiniteNumber(check.target.target);
        if (
          baseline !== null &&
          target !== null &&
          (check.kind !== base.kind || !isTargetSame(base.target, check.target))
        ) {
          patch.target = {
            name: check.target.name.trim(),
            unit: check.target.unit.trim(),
            direction: check.target.direction,
            baseline,
            baseline_unit: null,
            target,
          };
          changed = true;
        }
      } else if (
        check.kind === "judgment" &&
        check.deciderId &&
        (check.kind !== base.kind || check.deciderId !== base.deciderId)
      ) {
        patch.decider = check.deciderId;
        changed = true;
      }
      if (changed) checkChanges.push(patch);
    } else if (!check.removed) {
      const added: NonNullable<GoalEdits["checks"]>[number] = {
        wording: check.wording.trim(),
        kind: check.kind,
      };
      const evidence = check.evidenceNeeded.trim();
      if (evidence) added.evidence_needed = evidence;
      if (check.kind === "target") {
        const baseline = parseFiniteNumber(check.target.baseline);
        const target = parseFiniteNumber(check.target.target);
        if (baseline !== null && target !== null) {
          added.target = {
            name: check.target.name.trim(),
            unit: check.target.unit.trim(),
            direction: check.target.direction,
            baseline,
            baseline_unit: null,
            target,
          };
        }
      } else if (check.kind === "judgment" && check.deciderId) {
        added.decider = check.deciderId;
      }
      checkChanges.push(added);
    }
  }
  if (checkChanges.length > 0) edits.checks = checkChanges;
  if (remove.length > 0) edits.remove = remove;

  const addedGate = draft.gates.find(
    (gate) => !gate.existingId && !gate.removed,
  );
  const editedGate = draft.gates.find((gate) => isGateChanged(source, gate));
  const removedGate = draft.gates.find(
    (gate) => gate.existingId !== null && gate.removed,
  );
  if (addedGate || editedGate || removedGate) {
    const gates: NonNullable<GoalEdits["gates"]> = {};
    if (addedGate) {
      gates.add = {
        wording: addedGate.wording.trim(),
        person: addedGate.personId,
      };
    }
    if (editedGate && editedGate.existingId) {
      const base = source.gates.find(
        (item) => item.id === editedGate.existingId,
      );
      if (base) {
        gates.edit = {
          gate: editedGate.existingId,
          ...(editedGate.wording.trim() !== base.wording.trim()
            ? { wording: editedGate.wording.trim() }
            : {}),
          ...(editedGate.personId !== base.personId
            ? { person: editedGate.personId }
            : {}),
        };
      }
    }
    if (removedGate && removedGate.existingId) {
      gates.remove = removedGate.existingId;
    }
    edits.gates = gates;
  }

  return edits;
}

export function goalEditsSignature(edits: GoalEdits): string {
  return JSON.stringify(edits);
}

let nextLocalItem = 0;
export function nextEditLocalId(prefix: string): string {
  nextLocalItem += 1;
  return `${prefix}-${String(nextLocalItem)}`;
}
