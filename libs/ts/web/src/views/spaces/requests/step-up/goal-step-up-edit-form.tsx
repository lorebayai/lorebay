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
} from "../../../../api/decision-review";
import { CADENCE_OPTIONS, type GoalEditDraft } from "./goal-step-up-edit-draft";
import {
  GoalEditChecksSection,
  GoalEditGatesSection,
} from "./goal-step-up-edit-sections";
import css from "./goal-step-up-edit-form.module.css";

export {
  buildGoalEdits,
  createGoalEditDraft,
  goalEditsSignature,
  reconcileGoalEditDraft,
  validateGoalEditDraft,
  type GoalEditCheckDraft,
  type GoalEditDraft,
  type GoalEditGateDraft,
  type GoalEditValidationError,
} from "./goal-step-up-edit-draft";

export type GoalEditOpenSections = {
  constraints?: boolean;
  budget?: boolean;
  checks?: boolean;
  gates?: boolean;
};

export function GoalStepUpEditForm({
  source,
  draft,
  members,
  phone,
  disabled,
  error,
  initialOpen,
  onChange,
}: {
  source: GoalEditSource;
  draft: GoalEditDraft;
  members: readonly GoalEditMember[];
  phone: boolean;
  disabled: boolean;
  error?: string;
  initialOpen?: GoalEditOpenSections;
  onChange: (next: GoalEditDraft) => void;
}) {
  const t = useTranslations();

  return (
    <div className={css.form}>
      <h2 className={css.heading}>{t("web.goalStepUp.editFieldsHeading")}</h2>

      <Field>
        <FieldLabel>{t("web.goalStepUp.fieldTitle")}</FieldLabel>
        <Input
          dir="auto"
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

      <Disclosure defaultOpen={Boolean(initialOpen?.constraints)}>
        <DisclosureTrigger variant="line">
          {t("web.goalStepUp.fieldConstraints")}
        </DisclosureTrigger>
        <DisclosurePanel>
          <div className={css.sectionBody}>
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
          </div>
        </DisclosurePanel>
      </Disclosure>

      <Disclosure defaultOpen={Boolean(initialOpen?.budget)}>
        <DisclosureTrigger variant="line">
          {t("web.goalStepUp.fieldBudget")}
        </DisclosureTrigger>
        <DisclosurePanel>
          <div className={css.sectionBody}>
            <div className={css.sectionHead}>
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
                    <FieldLabel>
                      {t("web.goalStepUp.fieldBudgetAmount")}
                    </FieldLabel>
                    <Input
                      type="number"
                      min={0}
                      step="any"
                      value={draft.budgetAmount}
                      disabled={disabled}
                      onChange={(event) => {
                        onChange({
                          ...draft,
                          budgetAmount: event.target.value,
                        });
                      }}
                    />
                  </Field>
                  <Field>
                    <FieldLabel>
                      {t("web.goalStepUp.fieldBudgetUnit")}
                    </FieldLabel>
                    <Input
                      dir="auto"
                      value={draft.budgetUnit}
                      disabled={disabled}
                      onChange={(event) => {
                        onChange({ ...draft, budgetUnit: event.target.value });
                      }}
                    />
                  </Field>
                </div>
                <Field>
                  <FieldLabel>
                    {t("web.goalStepUp.fieldBudgetWords")}
                  </FieldLabel>
                  <Input
                    dir="auto"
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
        </DisclosurePanel>
      </Disclosure>

      <GoalEditChecksSection
        draft={draft}
        members={members}
        phone={phone}
        disabled={disabled}
        defaultOpen={Boolean(initialOpen?.checks)}
        onChange={onChange}
      />

      <GoalEditGatesSection
        source={source}
        draft={draft}
        members={members}
        phone={phone}
        disabled={disabled}
        defaultOpen={Boolean(initialOpen?.gates)}
        onChange={onChange}
      />

      {error && (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      )}
    </div>
  );
}
