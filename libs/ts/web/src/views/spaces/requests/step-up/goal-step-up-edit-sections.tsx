"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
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
} from "../../../../api/decision-review";
import {
  isGateChanged,
  nextEditLocalId,
  type GoalEditCheckDraft,
  type GoalEditDraft,
  type GoalEditGateDraft,
} from "./goal-step-up-edit-draft";
import css from "./goal-step-up-edit-form.module.css";

function checkRowClass(removed: boolean): string | undefined {
  return removed
    ? [css.item, css.itemRemoved].filter(Boolean).join(" ")
    : css.item;
}

export function GoalEditChecksSection({
  draft,
  members,
  phone,
  disabled,
  defaultOpen,
  onChange,
}: {
  draft: GoalEditDraft;
  members: readonly GoalEditMember[];
  phone: boolean;
  disabled: boolean;
  defaultOpen: boolean;
  onChange: (next: GoalEditDraft) => void;
}) {
  const t = useTranslations();
  const memberName = (id: string) =>
    members.find((member) => member.id === id)?.name;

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

  return (
    <Disclosure defaultOpen={defaultOpen}>
      <DisclosureTrigger variant="line">
        {t("web.goalStepUp.fieldChecksCount", { count: draft.checks.length })}
      </DisclosureTrigger>
      <DisclosurePanel>
        <div className={css.sectionBody}>
          <div className={css.sectionHead}>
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
                      localId: nextEditLocalId("check"),
                      existingId: null,
                      wording: "",
                      evidenceNeeded: "",
                      kind: "pass_fail",
                      target: {
                        name: "",
                        unit: "",
                        direction: "at_least",
                        baseline: "",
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
          {draft.checks.map((check, index) => (
            <div key={check.localId} className={checkRowClass(check.removed)}>
              <div className={css.itemHead}>
                <span className={css.itemKey}>
                  {check.existingId
                    ? t("web.goalStepUp.fieldCheckLabel", {
                        number: index + 1,
                      })
                    : t("web.goalStepUp.fieldNewCheck")}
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
                      dir="auto"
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
                              <SelectItem
                                key={kind}
                                value={kind}
                                disabled={
                                  kind === "judgment" && members.length === 0
                                }
                              >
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
                            dir="auto"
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
                            dir="auto"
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
                              if (value === "at_least" || value === "at_most") {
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
                                {t("web.goalStepUp.fieldTargetDirectionValue", {
                                  direction: check.target.direction,
                                })}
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
            </div>
          ))}
        </div>
      </DisclosurePanel>
    </Disclosure>
  );
}

export function GoalEditGatesSection({
  source,
  draft,
  members,
  phone,
  disabled,
  defaultOpen,
  onChange,
}: {
  source: GoalEditSource;
  draft: GoalEditDraft;
  members: readonly GoalEditMember[];
  phone: boolean;
  disabled: boolean;
  defaultOpen: boolean;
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
    <Disclosure defaultOpen={defaultOpen}>
      <DisclosureTrigger variant="line">
        {t("web.goalStepUp.fieldGatesCount", { count: draft.gates.length })}
      </DisclosureTrigger>
      <DisclosurePanel>
        <div className={css.sectionBody}>
          <div className={css.sectionHead}>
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
                      localId: nextEditLocalId("gate"),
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
              <div key={gate.localId} className={checkRowClass(gate.removed)}>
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
      </DisclosurePanel>
    </Disclosure>
  );
}
