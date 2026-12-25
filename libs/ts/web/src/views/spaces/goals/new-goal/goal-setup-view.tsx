"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { isReleased } from "../../../../capabilities";
import { DatePicker, type DatePickerProps } from "@lorebay/ui/date-picker";
import { useFormats, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { Input } from "@lorebay/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Textarea } from "@lorebay/ui/textarea";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Plus } from "lucide-react";
import { useId, useRef, useState } from "react";
import type {
  GoalGate,
  GoalListCheck,
  GoalTargetTerms,
} from "../goals-list/goals-list-model";
import css from "../decision-shell/decision-shell.module.css";
import { Cancel, Modal } from "@lorebay/ui/space-list";
import layout from "./goal-setup.module.css";

export const defaultGoalFinding = "a link or a note";
const isolate = (value: string) => `\u2068${value}\u2069`;
const noOffer = "";

export const cadences = [
  "Daily",
  "Weekly",
  "Every two weeks",
  "Monthly",
] as const;
const cadenceKeys = {
  Daily: "web.goals.setup.cadenceDaily",
  Weekly: "web.goals.setup.cadenceWeekly",
  "Every two weeks": "web.goals.setup.cadenceTwoWeeks",
  Monthly: "web.goals.setup.cadenceMonthly",
} as const;

type Due = NonNullable<DatePickerProps["value"]>;
type InitialGoalTerms = {
  title: string;
  outcome: string;
  due: Due;
  checks: readonly { wording: string; proof: string }[];
  constraints: string;
  cadence: string;
  budget: number | null;
};
type CheckKind = "pass-fail" | "target" | "judgment";
const kindKeys = {
  "pass-fail": "web.goals.setup.kindPassFail",
  target: "web.goals.setup.kindTarget",
  judgment: "web.goals.setup.kindJudgment",
} as const;
const periods = {
  day: "day",
  week: "week",
  two_weeks: "two weeks",
  month: "month",
} as const;
type Period = keyof typeof periods;
const periodKeys = {
  day: "web.goals.setup.periodDay",
  week: "web.goals.setup.periodWeek",
  two_weeks: "web.goals.setup.periodTwoWeeks",
  month: "web.goals.setup.periodMonth",
} as const;
const directionKeys = {
  at_most: "web.goals.setup.directionAtMost",
  at_least: "web.goals.setup.directionAtLeast",
} as const;
type CheckDraft = {
  key: number;
  wording: string;
  proof: string;
  kind: CheckKind;
  unit: string;
  direction: "at_most" | "at_least";
  baseline: string;
  target: string;
  decider: string;
};
export type GoalSetupDraft = {
  name: string;
  outcome: string;
  due?: string;
  period?: string;
  checks: GoalListCheck[];
  constraints: string;
  cadence?: string;
  budget?: number;
  gate?: GoalGateDraft;
  offer?: string;
};
function blankCheck(key: number, owner: string): CheckDraft {
  return {
    key,
    wording: "",
    proof: "",
    kind: "pass-fail",
    unit: "",
    direction: "at_most",
    baseline: "",
    target: "",
    decider: owner,
  };
}
function Picker<T extends string>({
  label,
  value,
  options,
  set,
}: {
  label: string;
  value: T;
  options: readonly { value: T; label: string }[];
  set: (value: T) => void;
}) {
  return (
    <Select
      value={value}
      onValueChange={(value) => {
        const option = options.find((option) => option.value === value);
        if (option) set(option.value);
      }}
    >
      <SelectTrigger aria-label={label}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectList>
          {options.map((option) => (
            <SelectItem value={option.value} key={option.value}>
              {option.label}
            </SelectItem>
          ))}
        </SelectList>
      </SelectContent>
    </Select>
  );
}
const options = <T extends string>(values: readonly T[]) =>
  values.map((value) => ({ value, label: value }));

export type GoalGateDraft = { action: string; approver: string };

export function goalGateWords(
  t: Translate,
  { action, approver }: GoalGateDraft,
) {
  return t("web.goals.setup.gateWords", {
    action: isolate(action.trim()),
    approver: isolate(approver),
  });
}

export function gateWords(t: Translate, gate: GoalGate) {
  return typeof gate === "string" ? gate : goalGateWords(t, gate);
}

export function targetTermsWords(
  t: Translate,
  format: Formats,
  terms: GoalTargetTerms,
) {
  if (typeof terms === "string") return terms;
  return t("web.goals.setup.targetTerms", {
    direction: t(directionKeys[terms.direction]),
    target: isolate(
      format.number(terms.target, { maximumSignificantDigits: 15 }),
    ),
    baseline: isolate(
      format.number(terms.baseline, { maximumSignificantDigits: 15 }),
    ),
    unit: isolate(terms.unit),
  });
}

export function cadenceWords(t: Translate, cadence: string) {
  return cadence in cadenceKeys
    ? t(cadenceKeys[cadence as keyof typeof cadenceKeys])
    : cadence;
}

export function GoalGateFields({
  value,
  approvers,
  optional,
  onChange,
}: {
  value: GoalGateDraft;
  approvers: readonly string[];
  optional?: boolean;
  onChange: (value: GoalGateDraft) => void;
}) {
  const t = useTranslations();
  const id = useId();
  return (
    <>
      <div className={css.field}>
        <label className={css.label} htmlFor={id}>
          {optional
            ? t.rich("web.goals.setup.askBeforeOptional", {
                opt: (chunks) => (
                  <span className={layout.optional}>{chunks}</span>
                ),
              })
            : t("web.goals.setup.actionAgentsMustAsk")}
        </label>
        <Input
          id={id}
          value={value.action}
          onValueChange={(action) => {
            onChange({ ...value, action });
          }}
          placeholder={t("web.goals.setup.actionPlaceholder")}
        />
      </div>
      {value.action.trim() && (
        <div className={css.field}>
          <span className={css.label}>{t("web.goals.setup.whoApproves")}</span>
          <Picker
            label={t("web.goals.setup.whoApproves")}
            value={value.approver}
            set={(approver) => {
              onChange({ ...value, approver });
            }}
            options={options(approvers)}
          />
        </div>
      )}
    </>
  );
}

type Errors = {
  name?: string;
  outcome?: string;
  due?: string;
  check?: string;
  budget?: string;
  targets?: Partial<Record<number, string>>;
};

export function GoalSetupView({
  space,
  owner,
  released,
  today,
  members,
  initialKind = "pass-fail",
  repeats,
  showSettings,
  initial,
  initialErrors,
  context,
  requireFutureDue,
  phone,
  onClose,
  onAction,
}: {
  space: string;
  owner: string;
  released: ReadonlySet<string>;
  today: string;
  members: readonly { id: string; name: string }[];
  initialKind?: CheckKind;
  repeats?: boolean;
  showSettings?: boolean;
  initial?: InitialGoalTerms;
  initialErrors?: Errors;
  context?: string;
  requireFutureDue?: boolean;
  phone: boolean;
  onClose: () => void;
  onAction: (
    action: GoalSetupDraft,
    fields: {
      due: Due | null;
      checks: readonly { wording: string; proof: string }[];
    },
  ) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const id = useId();
  const checkKinds =
    !requireFutureDue && isReleased("goal_check_forms", released);
  const errorsRef = useRef<HTMLDivElement>(null);
  const checkCounter = useRef(Math.max(2, (initial?.checks.length ?? 0) + 1));
  const [name, setName] = useState(initial?.title ?? "");
  const [outcome, setOutcome] = useState(initial?.outcome ?? "");
  const [due, setDue] = useState<Due | null>(initial?.due ?? null);
  const [draft, setDraft] = useState<CheckDraft[]>(() =>
    initial?.checks.length
      ? initial.checks.map((check, index) => ({
          ...blankCheck(index + 1, owner),
          ...check,
        }))
      : [
          {
            ...blankCheck(1, owner),
            kind: checkKinds ? initialKind : "pass-fail",
          },
        ],
  );
  const [repeating, setRepeating] = useState(!!repeats && !requireFutureDue);
  const [period, setPeriod] = useState<Period>(
    (Object.keys(periods) as Period[]).find(
      (value) => periods[value] === initial?.cadence,
    ) ?? "week",
  );
  const [gate, setGate] = useState<GoalGateDraft>({
    action: "",
    approver: owner,
  });
  const [offer, setOffer] = useState(noOffer);
  const [constraints, setConstraints] = useState(initial?.constraints ?? "");
  const [cadence, setCadence] = useState(initial?.cadence ?? "Weekly");
  const [budget, setBudget] = useState(initial?.budget?.toString() ?? "");
  const [invalidCheck, setInvalidCheck] = useState(0);
  const [errors, setErrors] = useState<Errors>(initialErrors ?? {});
  const [settingsOpen, setSettingsOpen] = useState(
    Boolean(showSettings || initialErrors?.budget),
  );

  function updateCheck<K extends keyof CheckDraft>(
    key: number,
    field: K,
    value: CheckDraft[K],
  ) {
    setDraft((previous) =>
      previous.map((check) =>
        check.key === key ? { ...check, [field]: value } : check,
      ),
    );
    setErrors((previous) => ({
      ...previous,
      check: field === "wording" ? undefined : previous.check,
      targets: { ...previous.targets, [key]: undefined },
    }));
  }

  function save() {
    const entries = (
      checkKinds
        ? draft
        : draft.map((check) => ({ ...check, kind: "pass-fail" as const }))
    ).filter(({ wording }) => wording.trim());
    const incompleteCheck = draft.findIndex(
      ({ wording, proof }) => !wording.trim() && Boolean(proof.trim()),
    );
    const targetErrors = Object.fromEntries(
      entries
        .filter(
          (check) =>
            check.kind === "target" &&
            (!check.unit.trim() ||
              !check.baseline.trim() ||
              !check.target.trim() ||
              !Number.isFinite(Number(check.baseline)) ||
              !Number.isFinite(Number(check.target))),
        )
        .map(({ key }) => [key, t("web.goals.setup.targetError")]),
    );
    const nextErrors: Errors = {
      name: name.trim() ? undefined : t("web.goals.setup.nameError"),
      outcome: outcome.trim() ? undefined : t("web.goals.setup.outcomeError"),
      due: repeating
        ? undefined
        : !due
          ? t("web.goals.setup.dueMissingError")
          : requireFutureDue && due <= today
            ? t("web.goals.setup.dueFutureError")
            : !initial && due < today
              ? t("web.goals.setup.dueTodayOrLaterError")
              : undefined,
      targets: Object.keys(targetErrors).length ? targetErrors : undefined,
      check:
        incompleteCheck >= 0
          ? t("web.goals.setup.checkWordingError")
          : entries.length
            ? undefined
            : t("web.goals.setup.checkMissingError"),
      budget:
        budget.trim() &&
        (!Number.isFinite(Number(budget)) || Number(budget) < 0)
          ? t("web.goals.setup.budgetError")
          : undefined,
    };
    setErrors(nextErrors);
    setInvalidCheck(Math.max(0, incompleteCheck));
    if (Object.values(nextErrors).some(Boolean)) {
      if (nextErrors.budget) setSettingsOpen(true);
      requestAnimationFrame(() =>
        errorsRef.current
          ?.querySelector<HTMLElement>('[aria-invalid="true"]')
          ?.focus(),
      );
      return;
    }
    onAction(
      {
        name: name.trim(),
        outcome: outcome.trim(),
        due: repeating ? undefined : (due ?? undefined),
        period: repeating ? periods[period] : undefined,
        checks: entries.map((check, index) => ({
          id: "C-" + String(initial ? check.key : index + 1),
          title: check.wording.trim(),
          state: "unchecked",
          finding: check.proof.trim() || defaultGoalFinding,
          summary: "Not checked yet",
          decider: check.kind === "judgment" ? check.decider : undefined,
          targetTerms:
            check.kind === "target"
              ? {
                  direction: check.direction,
                  target: Number(check.target),
                  baseline: Number(check.baseline),
                  unit: check.unit.trim(),
                }
              : undefined,
          target:
            check.kind === "target"
              ? {
                  name: check.wording.trim(),
                  direction: check.direction,
                  unit: check.unit.trim(),
                  baseline: Number(check.baseline),
                  target: Number(check.target),
                  readings: [],
                  version: 1,
                  lines: [],
                }
              : undefined,
        })),
        constraints: constraints.trim(),
        cadence: repeating ? undefined : cadence,
        budget: budget.trim() ? Number(budget) : undefined,
        gate: gate.action.trim()
          ? { action: gate.action.trim(), approver: gate.approver }
          : undefined,
        offer: offer === noOffer ? undefined : offer,
      },
      {
        due,
        checks: entries.map(({ wording, proof }) => ({
          wording: wording.trim(),
          proof: proof.trim(),
        })),
      },
    );
  }

  function error(field: Exclude<keyof Errors, "targets">) {
    return errors[field] ? (
      <p className={css.error} id={`${id}-${field}-error`} role="alert">
        {errors[field]}
      </p>
    ) : undefined;
  }

  function errorProps(field: Exclude<keyof Errors, "targets">) {
    return {
      "aria-invalid": Boolean(errors[field]) || undefined,
      "aria-describedby": errors[field] ? `${id}-${field}-error` : undefined,
    };
  }

  return (
    <Modal
      title={
        initial
          ? t("web.goals.setup.editTitle")
          : t("web.goals.setup.newTitle", { space: isolate(space) })
      }
      description={context}
      phone={phone}
      onClose={onClose}
      scrollBody
      action={
        <>
          <Cancel onClick={onClose} />
          <Button variant="primary" type="submit" form={id}>
            {initial
              ? t("web.goals.setup.saveChanges")
              : t("web.goals.setup.createGoal")}
          </Button>
        </>
      }
    >
      <div ref={errorsRef} className={layout.goalForm}>
        <form
          id={id}
          className={css.form}
          onSubmit={(event) => {
            event.preventDefault();
            save();
          }}
          noValidate
        >
          <div className={css.field}>
            <label className={css.label} htmlFor={`${id}-name`}>
              {t("web.goals.setup.titleLabel")}
            </label>
            <Input
              id={`${id}-name`}
              value={name}
              onValueChange={(value) => {
                setName(value);
                setErrors((previous) => ({ ...previous, name: undefined }));
              }}
              required
              {...errorProps("name")}
            />
            {error("name")}
          </div>
          <div className={css.field}>
            <label className={css.label} htmlFor={`${id}-outcome`}>
              {t("web.goals.setup.outcomeLabel")}
            </label>
            <Textarea
              id={`${id}-outcome`}
              rows={2}
              value={outcome}
              onValueChange={(value) => {
                setOutcome(value);
                setErrors((previous) => ({ ...previous, outcome: undefined }));
              }}
              required
              {...errorProps("outcome")}
            />
            {error("outcome")}
          </div>
          <div className={layout.formDates}>
            {repeating ? (
              <div className={css.field}>
                <span className={css.label}>{t("web.goals.setup.every")}</span>
                <Picker
                  label={t("web.goals.setup.every")}
                  value={period}
                  set={setPeriod}
                  options={(Object.keys(periods) as Period[]).map((value) => ({
                    value,
                    label: t(periodKeys[value]),
                  }))}
                />
              </div>
            ) : (
              <div className={css.field}>
                <span className={css.label}>{t("web.goals.setup.due")}</span>
                <DatePicker
                  today={today}
                  value={due}
                  onValueChange={(value) => {
                    setDue(value);
                    setErrors((previous) => ({ ...previous, due: undefined }));
                  }}
                  triggerLabel={(value) =>
                    value
                      ? t("web.goals.setup.dueTrigger", {
                          date: format.monthDay(value),
                        })
                      : t("web.goals.setup.chooseDueDate")
                  }
                  renderTrigger={<Button {...errorProps("due")} />}
                />
                {error("due")}
              </div>
            )}
            {!requireFutureDue && (
              <label className={layout.repeats}>
                <Checkbox
                  checked={repeating}
                  onCheckedChange={(checked) => {
                    setRepeating(checked === true);
                  }}
                >
                  <CheckboxIndicator />
                </Checkbox>
                {t("web.goals.setup.repeats")}
              </label>
            )}
          </div>
          <fieldset className={css.fields}>
            <legend className={css.label}>
              {t("web.goals.setup.howWillWeKnow")}
            </legend>
            {draft.map((check, index) => (
              <div className={layout.checkDraft} key={check.key}>
                <div className={layout.checkFields}>
                  <div className={css.field}>
                    <label
                      className={css.label}
                      htmlFor={`${id}-check-${String(check.key)}`}
                    >
                      {check.kind === "target"
                        ? t("web.goals.setup.targetName")
                        : t("web.goals.setup.checkNumber", {
                            number: format.number(index + 1, {
                              useGrouping: false,
                            }),
                          })}
                    </label>
                    <Input
                      id={`${id}-check-${String(check.key)}`}
                      value={check.wording}
                      onValueChange={(value) => {
                        updateCheck(check.key, "wording", value);
                      }}
                      {...(index === invalidCheck ? errorProps("check") : {})}
                    />
                    {index === invalidCheck && error("check")}
                  </div>
                  <div className={css.field}>
                    <label
                      className={css.label}
                      htmlFor={`${id}-proof-${String(check.key)}`}
                    >
                      {t.rich("web.goals.setup.proofToLookFor", {
                        opt: (chunks) => (
                          <span className={layout.optional}>{chunks}</span>
                        ),
                      })}
                    </label>
                    <Input
                      id={`${id}-proof-${String(check.key)}`}
                      value={check.proof}
                      onValueChange={(value) => {
                        updateCheck(check.key, "proof", value);
                      }}
                      placeholder={t("web.goals.setup.proofPlaceholder")}
                    />
                  </div>
                </div>
                {checkKinds && (
                  <>
                    <div className={css.field}>
                      <span className={css.label}>
                        {t("web.goals.setup.kindLabel")}
                      </span>
                      <Picker
                        label={t("web.goals.setup.kindForCheck", {
                          number: format.number(index + 1, {
                            useGrouping: false,
                          }),
                        })}
                        value={check.kind}
                        set={(value) => {
                          updateCheck(check.key, "kind", value);
                        }}
                        options={(Object.keys(kindKeys) as CheckKind[]).map(
                          (value) => ({
                            value,
                            label: t(kindKeys[value]),
                          }),
                        )}
                      />
                    </div>
                    {check.kind === "judgment" && (
                      <div className={css.field}>
                        <span className={css.label}>
                          {t("web.goals.setup.whoDecides")}
                        </span>
                        <Picker
                          label={t("web.goals.setup.whoDecides")}
                          value={check.decider}
                          set={(value) => {
                            updateCheck(check.key, "decider", value);
                          }}
                          options={options([
                            owner,
                            ...members
                              .map(({ name }) => name)
                              .filter((name) => name !== owner),
                          ])}
                        />
                      </div>
                    )}
                    {check.kind === "target" && (
                      <>
                        <div className={layout.checkFields}>
                          <div className={css.field}>
                            <span className={css.label}>
                              {t("web.goals.setup.directionLabel")}
                            </span>
                            <Picker
                              label={t("web.goals.setup.directionLabel")}
                              value={check.direction}
                              set={(value) => {
                                updateCheck(check.key, "direction", value);
                              }}
                              options={(["at_most", "at_least"] as const).map(
                                (value) => ({
                                  value,
                                  label: t(directionKeys[value]),
                                }),
                              )}
                            />
                          </div>
                          {(
                            [
                              ["unit", "web.goals.setup.unitLabel"],
                              ["baseline", "web.goals.setup.baselineLabel"],
                              ["target", "web.goals.setup.targetLabel"],
                            ] as const
                          ).map(([field, labelKey]) => (
                            <div className={css.field} key={field}>
                              <label
                                className={css.label}
                                htmlFor={`${id}-${field}-${String(check.key)}`}
                              >
                                {t(labelKey)}
                              </label>
                              <Input
                                id={`${id}-${field}-${String(check.key)}`}
                                value={check[field]}
                                onValueChange={(value) => {
                                  updateCheck(check.key, field, value);
                                }}
                                inputMode={
                                  field === "unit" ? undefined : "decimal"
                                }
                                aria-invalid={
                                  !!errors.targets?.[check.key] || undefined
                                }
                                aria-describedby={
                                  errors.targets?.[check.key]
                                    ? `${id}-target-error-${String(check.key)}`
                                    : undefined
                                }
                              />
                            </div>
                          ))}
                        </div>
                        {errors.targets?.[check.key] && (
                          <p
                            className={css.error}
                            id={`${id}-target-error-${String(check.key)}`}
                            role="alert"
                          >
                            {errors.targets[check.key]}
                          </p>
                        )}
                      </>
                    )}
                  </>
                )}
              </div>
            ))}
            <div>
              <Button
                variant="ghost"
                leadingIcon={Plus}
                type="button"
                onClick={() => {
                  setDraft((current) => [
                    ...current,
                    blankCheck(checkCounter.current++, owner),
                  ]);
                }}
              >
                {t("web.goals.setup.addCheck")}
              </Button>
            </div>
          </fieldset>
          <Disclosure open={settingsOpen} onOpenChange={setSettingsOpen}>
            <DisclosureTrigger>
              {t("web.goals.setup.moreSettings")}
            </DisclosureTrigger>
            <DisclosurePanel className={css.form}>
              <div className={css.field}>
                <label className={css.label} htmlFor={`${id}-constraints`}>
                  {t.rich("web.goals.setup.constraintsLabel", {
                    opt: (chunks) => (
                      <span className={layout.optional}>{chunks}</span>
                    ),
                  })}
                </label>
                <Textarea
                  id={`${id}-constraints`}
                  rows={2}
                  value={constraints}
                  onValueChange={setConstraints}
                />
              </div>
              {!repeating && (
                <div className={css.field}>
                  <span className={css.label}>
                    {t("web.goals.setup.updatesLabel")}
                  </span>
                  <Select
                    value={cadence}
                    onValueChange={(value) => {
                      if (typeof value === "string") setCadence(value);
                    }}
                  >
                    <SelectTrigger
                      aria-label={t("web.goals.setup.updatesLabel")}
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectList>
                        {cadences.map((value) => (
                          <SelectItem value={value} key={value}>
                            {t(cadenceKeys[value])}
                          </SelectItem>
                        ))}
                      </SelectList>
                    </SelectContent>
                  </Select>
                </div>
              )}
              <div className={css.field}>
                <label className={css.label} htmlFor={`${id}-budget`}>
                  {t.rich("web.goals.setup.budgetLabel", {
                    repeating: repeating ? "yes" : "no",
                    period,
                    opt: (chunks) => (
                      <span className={layout.optional}>{chunks}</span>
                    ),
                  })}
                </label>
                <Input
                  id={`${id}-budget`}
                  inputMode="decimal"
                  value={budget}
                  onValueChange={(value) => {
                    setBudget(value);
                    setErrors((previous) => ({
                      ...previous,
                      budget: undefined,
                    }));
                  }}
                  {...errorProps("budget")}
                />
                {error("budget")}
              </div>
              {!requireFutureDue && (
                <>
                  <GoalGateFields
                    value={gate}
                    onChange={setGate}
                    optional
                    approvers={[
                      owner,
                      ...members
                        .map(({ name }) => name)
                        .filter((name) => name !== owner),
                    ]}
                  />
                  <div className={css.field}>
                    <span className={css.label}>
                      {t("web.goals.setup.offerToMember")}
                    </span>
                    <Picker
                      label={t("web.goals.setup.offerToMember")}
                      value={offer}
                      set={setOffer}
                      options={[
                        { value: noOffer, label: t("web.goals.setup.noOne") },
                        ...options(
                          members
                            .map(({ name }) => name)
                            .filter((name) => name !== owner),
                        ),
                      ]}
                    />
                  </div>
                </>
              )}
            </DisclosurePanel>
          </Disclosure>
        </form>
      </div>
    </Modal>
  );
}
