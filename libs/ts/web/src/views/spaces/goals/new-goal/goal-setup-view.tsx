"use client";

import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { isReleased } from "../../../../release";
import type { Surface } from "../../../../api/discovery";
import { DatePicker, type DatePickerProps } from "@lorebay/ui/date-picker";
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
import type { GoalListCheck } from "../goals-list/goals-list-model";
import css from "../decision-shell/decision-shell.module.css";
import { Cancel, Modal } from "@lorebay/ui/space-list";
import layout from "./goal-setup.module.css";

const formatDay = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});

export const cadences = [
  "Daily",
  "Weekly",
  "Every two weeks",
  "Monthly",
] as const;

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
const kinds = {
  "pass-fail": "Pass/fail",
  target: "Target",
  judgment: "Judgment",
};
const periods = {
  Day: "day",
  Week: "week",
  "Two weeks": "two weeks",
  Month: "month",
};
type Period = keyof typeof periods;
type CheckDraft = {
  key: number;
  wording: string;
  proof: string;
  kind: CheckKind;
  unit: string;
  direction: "at most" | "at least";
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
  gate?: string;
  offer?: string;
};
function blankCheck(key: number, owner: string): CheckDraft {
  return {
    key,
    wording: "",
    proof: "",
    kind: "pass-fail",
    unit: "",
    direction: "at most",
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

export function goalGateWords({ action, approver }: GoalGateDraft) {
  return `${action.trim()} · ${approver} approves`;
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
  const id = useId();
  return (
    <>
      <div className={css.field}>
        <label className={css.label} htmlFor={id}>
          {optional ? (
            <>
              Ask before&nbsp;
              <span className={layout.optional}>·&nbsp;optional</span>
            </>
          ) : (
            "Action agents must ask about"
          )}
        </label>
        <Input
          id={id}
          value={value.action}
          onValueChange={(action) => {
            onChange({ ...value, action });
          }}
          placeholder="e.g. Payments over $1,000"
        />
      </div>
      {value.action.trim() && (
        <div className={css.field}>
          <span className={css.label}>Who approves?</span>
          <Picker
            label="Who approves?"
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
  released?: ReadonlySet<Surface>;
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
    ) ?? "Week",
  );
  const [gate, setGate] = useState<GoalGateDraft>({
    action: "",
    approver: owner,
  });
  const [offer, setOffer] = useState("No one");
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
        .map(({ key }) => [
          key,
          "Enter a unit, a numeric baseline and a numeric target.",
        ]),
    );
    const nextErrors: Errors = {
      name: name.trim() ? undefined : "Enter a title.",
      outcome: outcome.trim() ? undefined : "Describe the outcome.",
      due: repeating
        ? undefined
        : !due
          ? "Choose a due date."
          : !initial && requireFutureDue && due.localeCompare(today) <= 0
            ? "Choose a due date after today."
            : !initial && due.localeCompare(today) < 0
              ? "Choose today or a later date."
              : undefined,
      targets: Object.keys(targetErrors).length ? targetErrors : undefined,
      check:
        incompleteCheck >= 0
          ? "Enter the check wording."
          : entries.length
            ? undefined
            : "Add at least one check.",
      budget:
        budget.trim() &&
        (!Number.isFinite(Number(budget)) || Number(budget) < 0)
          ? "Enter a budget of $0 or more."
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
          finding: check.proof.trim() || "a link or a note",
          summary: "Not checked yet",
          decider: check.kind === "judgment" ? check.decider : undefined,
          targetTerms:
            check.kind === "target"
              ? `${check.direction} ${check.target.trim()} ${check.unit.trim()} · baseline ${check.baseline.trim()} ${check.unit.trim()}`
              : undefined,
          target:
            check.kind === "target"
              ? {
                  name: check.wording.trim(),
                  direction:
                    check.direction === "at most" ? "at_most" : "at_least",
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
        gate: gate.action.trim() ? goalGateWords(gate) : undefined,
        offer: offer === "No one" ? undefined : offer,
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
      title={initial ? "Edit goal" : `New goal in ${space}`}
      description={context}
      phone={phone}
      onClose={onClose}
      scrollBody
      action={
        <>
          <Cancel onClick={onClose} />
          <Button variant="primary" type="submit" form={id}>
            {initial ? "Save changes" : "Create goal"}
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
              Title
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
              Outcome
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
                <span className={css.label}>Every</span>
                <Picker
                  label="Every"
                  value={period}
                  set={setPeriod}
                  options={options(Object.keys(periods) as Period[])}
                />
              </div>
            ) : (
              <div className={css.field}>
                <span className={css.label}>Due</span>
                <DatePicker
                  today={today}
                  value={due}
                  onValueChange={(value) => {
                    setDue(value);
                    setErrors((previous) => ({ ...previous, due: undefined }));
                  }}
                  triggerLabel={(value) =>
                    value
                      ? `Due ${formatDay.format(new Date(value))}`
                      : "Choose a due date"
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
                Repeats
              </label>
            )}
          </div>
          <fieldset className={css.fields}>
            <legend className={css.label}>How will we know?</legend>
            {draft.map((check, index) => (
              <div className={layout.checkDraft} key={check.key}>
                <div className={layout.checkFields}>
                  <div className={css.field}>
                    <label
                      className={css.label}
                      htmlFor={`${id}-check-${String(check.key)}`}
                    >
                      {check.kind === "target"
                        ? "Target name"
                        : `Check ${String(index + 1)}`}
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
                      Proof to look for&nbsp;
                      <span className={layout.optional}>·&nbsp;optional</span>
                    </label>
                    <Input
                      id={`${id}-proof-${String(check.key)}`}
                      value={check.proof}
                      onValueChange={(value) => {
                        updateCheck(check.key, "proof", value);
                      }}
                      placeholder="e.g. the live page"
                    />
                  </div>
                </div>
                {checkKinds && (
                  <>
                    <div className={css.field}>
                      <span className={css.label}>Kind</span>
                      <Picker
                        label={`Kind for check ${String(index + 1)}`}
                        value={check.kind}
                        set={(value) => {
                          updateCheck(check.key, "kind", value);
                        }}
                        options={Object.entries(kinds).map(
                          ([value, label]) => ({
                            value: value as CheckKind,
                            label,
                          }),
                        )}
                      />
                    </div>
                    {check.kind === "judgment" && (
                      <div className={css.field}>
                        <span className={css.label}>Who decides?</span>
                        <Picker
                          label="Who decides?"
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
                            <span className={css.label}>Direction</span>
                            <Picker
                              label="Direction"
                              value={check.direction}
                              set={(value) => {
                                updateCheck(check.key, "direction", value);
                              }}
                              options={options([
                                "at most",
                                "at least",
                              ] as const)}
                            />
                          </div>
                          {(["unit", "baseline", "target"] as const).map(
                            (field) => (
                              <div className={css.field} key={field}>
                                <label
                                  className={css.label}
                                  htmlFor={`${id}-${field}-${String(check.key)}`}
                                >
                                  {field.charAt(0).toUpperCase() +
                                    field.slice(1)}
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
                            ),
                          )}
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
                  setDraft((old) => [
                    ...old,
                    blankCheck(checkCounter.current++, owner),
                  ]);
                }}
              >
                Add a check
              </Button>
            </div>
          </fieldset>
          <Disclosure open={settingsOpen} onOpenChange={setSettingsOpen}>
            <DisclosureTrigger>More goal settings</DisclosureTrigger>
            <DisclosurePanel className={css.form}>
              <div className={css.field}>
                <label className={css.label} htmlFor={`${id}-constraints`}>
                  Constraints&nbsp;
                  <span className={layout.optional}>·&nbsp;optional</span>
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
                  <span className={css.label}>Updates</span>
                  <Select
                    value={cadence}
                    onValueChange={(value) => {
                      if (typeof value === "string") setCadence(value);
                    }}
                  >
                    <SelectTrigger aria-label="Updates">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectList>
                        {cadences.map((value) => (
                          <SelectItem value={value} key={value}>
                            {value}
                          </SelectItem>
                        ))}
                      </SelectList>
                    </SelectContent>
                  </Select>
                </div>
              )}
              <div className={css.field}>
                <label className={css.label} htmlFor={`${id}-budget`}>
                  Budget in dollars{repeating ? ` per ${periods[period]}` : ""}
                  &nbsp;
                  <span className={layout.optional}>·&nbsp;optional</span>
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
                    <span className={css.label}>Offer to another member</span>
                    <Picker
                      label="Offer to another member"
                      value={offer}
                      set={setOffer}
                      options={options([
                        "No one",
                        ...members
                          .map(({ name }) => name)
                          .filter((name) => name !== owner),
                      ])}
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
