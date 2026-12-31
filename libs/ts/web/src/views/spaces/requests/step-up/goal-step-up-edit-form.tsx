"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Textarea } from "@lorebay/ui/textarea";
import type {
  GoalEditMember,
  GoalEditSource,
  GoalEdits,
} from "../../../../api/decision-review";
import css from "./goal-step-up-edit-form.module.css";

const CADENCE_OPTIONS = [
  "daily",
  "weekly",
  "monthly",
  "day",
  "week",
  "two_weeks",
  "month",
] as const;

export type GoalEditCheckDraft = {
  localId: string;
  existingId: string | null;
  key: string | null;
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
    checks: source.checks.map((check) => ({
      localId: check.id,
      existingId: check.id,
      key: check.key,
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
            baseline: "0",
            target: "",
          },
      deciderId: check.deciderId ?? "",
      removed: false,
    })),
    gates: source.gates.map((gate) => ({
      localId: gate.id,
      existingId: gate.id,
      wording: gate.wording,
      personId: gate.personId,
      removed: false,
    })),
  };
}

function isGateChanged(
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
    const amount = Number(draft.budgetAmount);
    const unit = draft.budgetUnit.trim();
    const words = draft.budgetWords.trim();
    const same =
      source.budget !== null &&
      Number.isFinite(amount) &&
      amount === source.budget.amount &&
      unit === source.budget.unit.trim() &&
      words === source.budget.words.trim();
    if (!same) {
      edits.budget = {
        amount: Number.isFinite(amount) ? amount : 0,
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
      if (changed) checkChanges.push(patch);
    } else if (!check.removed) {
      const added: NonNullable<GoalEdits["checks"]>[number] = {
        wording: check.wording.trim(),
        kind: check.kind,
      };
      const evidence = check.evidenceNeeded.trim();
      if (evidence) added.evidence_needed = evidence;
      if (check.kind === "target") {
        added.target = {
          name: check.target.name.trim(),
          unit: check.target.unit.trim(),
          direction: check.target.direction,
          baseline: Number(check.target.baseline),
          baseline_unit: null,
          target: Number(check.target.target),
        };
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
function localId(prefix: string): string {
  nextLocalItem += 1;
  return `${prefix}-${String(nextLocalItem)}`;
}

export function GoalStepUpEditForm({
  source,
  draft,
  members,
  phone,
  disabled,
  error,
  onChange,
}: {
  source: GoalEditSource;
  draft: GoalEditDraft;
  members: readonly GoalEditMember[];
  phone: boolean;
  disabled: boolean;
  error?: string;
  onChange: (next: GoalEditDraft) => void;
}) {
  const t = useTranslations();
  const memberName = (id: string) =>
    members.find((member) => member.id === id)?.name;
  const hasAddedGate = draft.gates.some(
    (gate) => !gate.existingId && !gate.removed,
  );
  const editedGateId =
    draft.gates.find((gate) => isGateChanged(source, gate))?.existingId ?? null;
  const removedGateId =
    draft.gates.find((gate) => gate.existingId !== null && gate.removed)
      ?.existingId ?? null;

  const updateCheck = (
    targetId: string,
    patch: (check: GoalEditCheckDraft) => GoalEditCheckDraft,
  ) => {
    onChange({
      ...draft,
      checks: draft.checks.map((check) =>
        check.localId === targetId ? patch(check) : check,
      ),
    });
  };

  const updateGate = (
    targetId: string,
    patch: (gate: GoalEditGateDraft) => GoalEditGateDraft,
  ) => {
    onChange({
      ...draft,
      gates: draft.gates.map((gate) =>
        gate.localId === targetId ? patch(gate) : gate,
      ),
    });
  };

  return (
    <div className={css.form}>
      <h2 className={css.heading}>{t("web.goalStepUp.editFieldsHeading")}</h2>

      <Field>
        <FieldLabel>{t("web.goalStepUp.fieldTitle")}</FieldLabel>
        <Input
          value={draft.title}
          disabled={disabled}
          onChange={(event) => {
            onChange({ ...draft, title: event.target.value });
          }}
        />
      </Field>

      <Field>
        <FieldLabel>{t("web.goalStepUp.fieldOutcome")}</FieldLabel>
        <Textarea
          rows={3}
          value={draft.outcome}
          disabled={disabled}
          onChange={(event) => {
            onChange({ ...draft, outcome: event.target.value });
          }}
        />
      </Field>

      <Field>
        <FieldLabel>{t("web.goalStepUp.fieldConstraints")}</FieldLabel>
        <Textarea
          rows={2}
          value={draft.constraints}
          disabled={disabled}
          onChange={(event) => {
            onChange({ ...draft, constraints: event.target.value });
          }}
        />
      </Field>

      {!source.period && (
        <div className={css.row}>
          <Field>
            <FieldLabel>{t("web.goalStepUp.fieldDeadline")}</FieldLabel>
            <Input
              type="date"
              value={draft.deadline}
              disabled={disabled}
              onChange={(event) => {
                onChange({ ...draft, deadline: event.target.value });
              }}
            />
          </Field>
          <div className={css.fieldStack}>
            <Select
              presentation={phone ? "sheet" : "auto"}
              value={draft.cadence}
              disabled={disabled}
              onValueChange={(value) => {
                if (value) onChange({ ...draft, cadence: value });
              }}
            >
              <SelectLabel>{t("web.goalStepUp.fieldCadence")}</SelectLabel>
              <SelectTrigger size={phone ? "lg" : undefined}>
                <SelectValue>
                  {t("web.goalStepUp.cadenceOption", { value: draft.cadence })}
                </SelectValue>
              </SelectTrigger>
              <SelectContent sheetTitle={t("web.goalStepUp.fieldCadence")}>
                <SelectList>
                  {CADENCE_OPTIONS.map((option) => (
                    <SelectItem key={option} value={option}>
                      {t("web.goalStepUp.cadenceOption", { value: option })}
                    </SelectItem>
                  ))}
                </SelectList>
              </SelectContent>
            </Select>
          </div>
        </div>
      )}

      <div className={css.section}>
        <div className={css.sectionHead}>
          <h3 className={css.sectionTitle}>
            {t("web.goalStepUp.fieldBudget")}
          </h3>
          {draft.hasBudget ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={disabled}
              onClick={() => {
                onChange({
                  ...draft,
                  hasBudget: false,
                  budgetAmount: "",
                  budgetUnit: "",
                  budgetWords: "",
                });
              }}
            >
              {t("web.goalStepUp.fieldClearBudget")}
            </Button>
          ) : (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={disabled}
              onClick={() => {
                onChange({
                  ...draft,
                  hasBudget: true,
                  budgetAmount: source.budget
                    ? String(source.budget.amount)
                    : "0",
                  budgetUnit: source.budget?.unit ?? "USD",
                  budgetWords: source.budget?.words ?? "",
                });
              }}
            >
              {t("web.goalStepUp.fieldAddBudget")}
            </Button>
          )}
        </div>
        {draft.hasBudget && (
          <>
            <div className={css.row}>
              <Field>
                <FieldLabel>{t("web.goalStepUp.fieldBudgetAmount")}</FieldLabel>
                <Input
                  type="number"
                  min={0}
                  step="any"
                  value={draft.budgetAmount}
                  disabled={disabled}
                  onChange={(event) => {
                    onChange({ ...draft, budgetAmount: event.target.value });
                  }}
                />
              </Field>
              <Field>
                <FieldLabel>{t("web.goalStepUp.fieldBudgetUnit")}</FieldLabel>
                <Input
                  value={draft.budgetUnit}
                  disabled={disabled}
                  onChange={(event) => {
                    onChange({ ...draft, budgetUnit: event.target.value });
                  }}
                />
              </Field>
            </div>
            <Field>
              <FieldLabel>{t("web.goalStepUp.fieldBudgetWords")}</FieldLabel>
              <Input
                value={draft.budgetWords}
                disabled={disabled}
                onChange={(event) => {
                  onChange({ ...draft, budgetWords: event.target.value });
                }}
              />
            </Field>
          </>
        )}
      </div>

      <div className={css.section}>
        <div className={css.sectionHead}>
          <h3 className={css.sectionTitle}>
            {t("web.goalStepUp.fieldChecks")}
          </h3>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={disabled}
            onClick={() => {
              onChange({
                ...draft,
                checks: [
                  ...draft.checks,
                  {
                    localId: localId("check"),
                    existingId: null,
                    key: null,
                    wording: "",
                    evidenceNeeded: "",
                    kind: "pass_fail",
                    target: {
                      name: "",
                      unit: "",
                      direction: "at_least",
                      baseline: "0",
                      target: "",
                    },
                    deciderId: members[0]?.id ?? "",
                    removed: false,
                  },
                ],
              });
            }}
          >
            {t("web.goalStepUp.fieldAddCheck")}
          </Button>
        </div>

        {draft.checks.map((check) => (
          <div
            key={check.localId}
            className={
              check.removed
                ? [css.item, css.itemRemoved].filter(Boolean).join(" ")
                : css.item
            }
          >
            <div className={css.itemHead}>
              <span className={css.itemKey}>
                {check.key ?? t("web.goalStepUp.fieldNewCheck")}
              </span>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                disabled={disabled}
                onClick={() => {
                  if (!check.existingId) {
                    onChange({
                      ...draft,
                      checks: draft.checks.filter(
                        (item) => item.localId !== check.localId,
                      ),
                    });
                    return;
                  }
                  updateCheck(check.localId, (current) => ({
                    ...current,
                    removed: !current.removed,
                  }));
                }}
              >
                {t(
                  check.removed
                    ? "web.goalStepUp.fieldKeepCheck"
                    : "web.goalStepUp.fieldRemoveCheck",
                )}
              </Button>
            </div>
            {!check.removed && (
              <>
                <Field>
                  <FieldLabel>
                    {t("web.goalStepUp.fieldCheckWording")}
                  </FieldLabel>
                  <Textarea
                    rows={2}
                    value={check.wording}
                    disabled={disabled}
                    onChange={(event) => {
                      updateCheck(check.localId, (current) => ({
                        ...current,
                        wording: event.target.value,
                      }));
                    }}
                  />
                </Field>
                <Field>
                  <FieldLabel>
                    {t("web.goalStepUp.fieldCheckEvidence")}
                  </FieldLabel>
                  <Input
                    value={check.evidenceNeeded}
                    disabled={disabled}
                    onChange={(event) => {
                      updateCheck(check.localId, (current) => ({
                        ...current,
                        evidenceNeeded: event.target.value,
                      }));
                    }}
                  />
                </Field>
                {check.existingId ? (
                  check.kind !== "pass_fail" && (
                    <p className={css.itemMeta}>
                      {t("web.goalStepUp.fieldCheckKindValue", {
                        kind: check.kind,
                      })}
                    </p>
                  )
                ) : (
                  <>
                    <div className={css.fieldStack}>
                      <Select
                        presentation={phone ? "sheet" : "auto"}
                        value={check.kind}
                        disabled={disabled}
                        onValueChange={(value) => {
                          if (
                            value === "pass_fail" ||
                            value === "target" ||
                            value === "judgment"
                          ) {
                            updateCheck(check.localId, (current) => ({
                              ...current,
                              kind: value,
                            }));
                          }
                        }}
                      >
                        <SelectLabel>
                          {t("web.goalStepUp.fieldCheckKind")}
                        </SelectLabel>
                        <SelectTrigger size={phone ? "lg" : undefined}>
                          <SelectValue>
                            {t("web.goalStepUp.fieldCheckKindValue", {
                              kind: check.kind,
                            })}
                          </SelectValue>
                        </SelectTrigger>
                        <SelectContent
                          sheetTitle={t("web.goalStepUp.fieldCheckKind")}
                        >
                          <SelectList>
                            {(["pass_fail", "target", "judgment"] as const).map(
                              (kind) => (
                                <SelectItem key={kind} value={kind}>
                                  {t("web.goalStepUp.fieldCheckKindValue", {
                                    kind,
                                  })}
                                </SelectItem>
                              ),
                            )}
                          </SelectList>
                        </SelectContent>
                      </Select>
                    </div>
                    {check.kind === "target" && (
                      <>
                        <div className={css.row}>
                          <Field>
                            <FieldLabel>
                              {t("web.goalStepUp.fieldTargetName")}
                            </FieldLabel>
                            <Input
                              value={check.target.name}
                              disabled={disabled}
                              onChange={(event) => {
                                updateCheck(check.localId, (current) => ({
                                  ...current,
                                  target: {
                                    ...current.target,
                                    name: event.target.value,
                                  },
                                }));
                              }}
                            />
                          </Field>
                          <Field>
                            <FieldLabel>
                              {t("web.goalStepUp.fieldTargetUnit")}
                            </FieldLabel>
                            <Input
                              value={check.target.unit}
                              disabled={disabled}
                              onChange={(event) => {
                                updateCheck(check.localId, (current) => ({
                                  ...current,
                                  target: {
                                    ...current.target,
                                    unit: event.target.value,
                                  },
                                }));
                              }}
                            />
                          </Field>
                        </div>
                        <div className={css.row}>
                          <div className={css.fieldStack}>
                            <Select
                              presentation={phone ? "sheet" : "auto"}
                              value={check.target.direction}
                              disabled={disabled}
                              onValueChange={(value) => {
                                if (
                                  value === "at_least" ||
                                  value === "at_most"
                                ) {
                                  updateCheck(check.localId, (current) => ({
                                    ...current,
                                    target: {
                                      ...current.target,
                                      direction: value,
                                    },
                                  }));
                                }
                              }}
                            >
                              <SelectLabel>
                                {t("web.goalStepUp.fieldTargetDirection")}
                              </SelectLabel>
                              <SelectTrigger size={phone ? "lg" : undefined}>
                                <SelectValue>
                                  {t(
                                    "web.goalStepUp.fieldTargetDirectionValue",
                                    {
                                      direction: check.target.direction,
                                    },
                                  )}
                                </SelectValue>
                              </SelectTrigger>
                              <SelectContent
                                sheetTitle={t(
                                  "web.goalStepUp.fieldTargetDirection",
                                )}
                              >
                                <SelectList>
                                  {(["at_least", "at_most"] as const).map(
                                    (direction) => (
                                      <SelectItem
                                        key={direction}
                                        value={direction}
                                      >
                                        {t(
                                          "web.goalStepUp.fieldTargetDirectionValue",
                                          { direction },
                                        )}
                                      </SelectItem>
                                    ),
                                  )}
                                </SelectList>
                              </SelectContent>
                            </Select>
                          </div>
                          <Field>
                            <FieldLabel>
                              {t("web.goalStepUp.fieldTargetBaseline")}
                            </FieldLabel>
                            <Input
                              type="number"
                              step="any"
                              value={check.target.baseline}
                              disabled={disabled}
                              onChange={(event) => {
                                updateCheck(check.localId, (current) => ({
                                  ...current,
                                  target: {
                                    ...current.target,
                                    baseline: event.target.value,
                                  },
                                }));
                              }}
                            />
                          </Field>
                          <Field>
                            <FieldLabel>
                              {t("web.goalStepUp.fieldTargetValue")}
                            </FieldLabel>
                            <Input
                              type="number"
                              step="any"
                              value={check.target.target}
                              disabled={disabled}
                              onChange={(event) => {
                                updateCheck(check.localId, (current) => ({
                                  ...current,
                                  target: {
                                    ...current.target,
                                    target: event.target.value,
                                  },
                                }));
                              }}
                            />
                          </Field>
                        </div>
                      </>
                    )}
                    {check.kind === "judgment" && members.length > 0 && (
                      <div className={css.fieldStack}>
                        <Select
                          presentation={phone ? "sheet" : "auto"}
                          value={check.deciderId}
                          disabled={disabled}
                          onValueChange={(value) => {
                            if (value) {
                              updateCheck(check.localId, (current) => ({
                                ...current,
                                deciderId: value,
                              }));
                            }
                          }}
                        >
                          <SelectLabel>
                            {t("web.goalStepUp.fieldCheckDecider")}
                          </SelectLabel>
                          <SelectTrigger size={phone ? "lg" : undefined}>
                            <SelectValue>
                              {memberName(check.deciderId) ??
                                t("web.goalStepUp.fieldPickMember")}
                            </SelectValue>
                          </SelectTrigger>
                          <SelectContent
                            sheetTitle={t("web.goalStepUp.fieldCheckDecider")}
                          >
                            <SelectList>
                              {members.map((member) => (
                                <SelectItem key={member.id} value={member.id}>
                                  {member.name}
                                </SelectItem>
                              ))}
                            </SelectList>
                          </SelectContent>
                        </Select>
                      </div>
                    )}
                  </>
                )}
              </>
            )}
          </div>
        ))}
      </div>

      <div className={css.section}>
        <div className={css.sectionHead}>
          <h3 className={css.sectionTitle}>{t("web.goalStepUp.fieldGates")}</h3>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={disabled || hasAddedGate || members.length === 0}
            onClick={() => {
              onChange({
                ...draft,
                gates: [
                  ...draft.gates,
                  {
                    localId: localId("gate"),
                    existingId: null,
                    wording: "",
                    personId: members[0]?.id ?? "",
                    removed: false,
                  },
                ],
              });
            }}
          >
            {t("web.goalStepUp.fieldAddGate")}
          </Button>
        </div>

        {draft.gates.map((gate) => {
          const editLocked =
            gate.existingId !== null &&
            editedGateId !== null &&
            editedGateId !== gate.existingId;
          const removeLocked =
            gate.existingId !== null &&
            removedGateId !== null &&
            removedGateId !== gate.existingId;
          return (
            <div
              key={gate.localId}
              className={
                gate.removed
                  ? [css.item, css.itemRemoved].filter(Boolean).join(" ")
                  : css.item
              }
            >
              <div className={css.itemHead}>
                <span className={css.itemKey}>
                  {t(
                    gate.existingId
                      ? "web.goalStepUp.fieldGateLabel"
                      : "web.goalStepUp.fieldNewGate",
                  )}
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  disabled={disabled || (removeLocked && !gate.removed)}
                  onClick={() => {
                    if (!gate.existingId) {
                      onChange({
                        ...draft,
                        gates: draft.gates.filter(
                          (item) => item.localId !== gate.localId,
                        ),
                      });
                      return;
                    }
                    const base = source.gates.find(
                      (item) => item.id === gate.existingId,
                    );
                    updateGate(gate.localId, (current) => ({
                      ...current,
                      wording:
                        !current.removed && base
                          ? base.wording
                          : current.wording,
                      personId:
                        !current.removed && base
                          ? base.personId
                          : current.personId,
                      removed: !current.removed,
                    }));
                  }}
                >
                  {t(
                    gate.removed
                      ? "web.goalStepUp.fieldKeepGate"
                      : "web.goalStepUp.fieldRemoveGate",
                  )}
                </Button>
              </div>
              {!gate.removed && (
                <>
                  <Field>
                    <FieldLabel>
                      {t("web.goalStepUp.fieldGateWording")}
                    </FieldLabel>
                    <Textarea
                      rows={2}
                      value={gate.wording}
                      disabled={disabled || editLocked}
                      onChange={(event) => {
                        updateGate(gate.localId, (current) => ({
                          ...current,
                          wording: event.target.value,
                        }));
                      }}
                    />
                  </Field>
                  {members.length > 0 && (
                    <div className={css.fieldStack}>
                      <Select
                        presentation={phone ? "sheet" : "auto"}
                        value={gate.personId}
                        disabled={disabled || editLocked}
                        onValueChange={(value) => {
                          if (value) {
                            updateGate(gate.localId, (current) => ({
                              ...current,
                              personId: value,
                            }));
                          }
                        }}
                      >
                        <SelectLabel>
                          {t("web.goalStepUp.fieldGatePerson")}
                        </SelectLabel>
                        <SelectTrigger size={phone ? "lg" : undefined}>
                          <SelectValue>
                            {memberName(gate.personId) ??
                              t("web.goalStepUp.fieldPickMember")}
                          </SelectValue>
                        </SelectTrigger>
                        <SelectContent
                          sheetTitle={t("web.goalStepUp.fieldGatePerson")}
                        >
                          <SelectList>
                            {members.map((member) => (
                              <SelectItem key={member.id} value={member.id}>
                                {member.name}
                              </SelectItem>
                            ))}
                          </SelectList>
                        </SelectContent>
                      </Select>
                    </div>
                  )}
                </>
              )}
            </div>
          );
        })}
      </div>

      {error && (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      )}
    </div>
  );
}
