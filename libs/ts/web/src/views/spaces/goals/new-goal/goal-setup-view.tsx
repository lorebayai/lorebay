"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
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
import { ArrowLeft, ChevronDown, Pencil, Trash2 } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import type { GoalGate, GoalListCheck } from "../goals-list/goals-list-model";
import type { GoalCheck } from "../goal-page/goal-model";
import css from "../decision-shell/decision-shell.module.css";
import layout from "./goal-setup.module.css";
import { firstPeriodEnd, type Period } from "./period-preview";
import { defaultGoalDue, deriveGoalShortName } from "./short-name";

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
export type InitialGoalCheck = {
  id?: string;
  key?: string;
  wording: string;
  proof: string;
  kind?: CheckKind;
  targetName?: string;
  unit?: string;
  direction?: "at_most" | "at_least";
  baseline?: string;
  target?: string;
  decider?: string;
  deciderLabel?: string;
};
export type InitialGoalTerms = {
  title: string;
  outcome: string;
  due: Due;
  checks: readonly InitialGoalCheck[];
  constraints: string;
  cadence: string;
  budget: number | null;
  budgetUnit?: string;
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
  id?: string;
  checkKey?: string;
  wording: string;
  proof: string;
  kind: CheckKind;
  targetName?: string;
  unit: string;
  direction: "at_most" | "at_least";
  baseline: string;
  target: string;
  decider: string;
  deciderLabel?: string;
};
export type GoalSetupDraft = {
  name: string;
  outcome: string;
  due?: string;
  period?: Period;
  checks: GoalListCheck[];
  constraints: string;
  cadence?: string;
  budget?: number;
  budgetUnit?: string;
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
  invalid,
  describedBy,
  phone,
  set,
}: {
  label: string;
  value: T;
  options: readonly { value: T; label: string }[];
  invalid?: boolean;
  describedBy?: string;
  phone?: boolean;
  set: (value: T) => void;
}) {
  return (
    <Select
      presentation={phone ? "sheet" : undefined}
      value={value}
      onValueChange={(value) => {
        const option = options.find((option) => option.value === value);
        if (option) set(option.value);
      }}
    >
      <SelectTrigger
        aria-label={label}
        aria-invalid={invalid || undefined}
        aria-describedby={describedBy}
      >
        <SelectValue />
      </SelectTrigger>
      <SelectContent sheetTitle={label}>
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
  target: Pick<
    NonNullable<GoalCheck["target"]>,
    "direction" | "target" | "baseline" | "unit"
  >,
) {
  return t("web.goals.setup.targetTerms", {
    direction: t(directionKeys[target.direction]),
    target: isolate(
      format.number(target.target, { maximumSignificantDigits: 15 }),
    ),
    baseline: isolate(
      format.number(target.baseline, { maximumSignificantDigits: 15 }),
    ),
    unit: isolate(target.unit),
  });
}

export function cadenceWords(t: Translate, cadence: string) {
  return Object.hasOwn(cadenceKeys, cadence)
    ? t(cadenceKeys[cadence as keyof typeof cadenceKeys])
    : cadence;
}

export function GoalGateFields({
  value,
  approvers,
  optional,
  error,
  approverError,
  phone,
  onChange,
}: {
  value: GoalGateDraft;
  approvers: readonly (string | { id: string; name: string })[];
  optional?: boolean;
  error?: string;
  approverError?: string;
  phone?: boolean;
  onChange: (value: GoalGateDraft) => void;
}) {
  const t = useTranslations();
  const id = useId();
  const approverOptions = approvers.map((entry) =>
    typeof entry === "string"
      ? { value: entry, label: entry }
      : { value: entry.id, label: entry.name },
  );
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
          dir="auto"
          id={id}
          value={value.action}
          onValueChange={(action) => {
            onChange({ ...value, action });
          }}
          placeholder={t("web.goals.setup.actionPlaceholder")}
          aria-invalid={Boolean(error) || undefined}
          aria-describedby={error ? `${id}-error` : undefined}
        />
        {error && (
          <p className={css.error} id={`${id}-error`} role="alert">
            {error}
          </p>
        )}
      </div>
      {value.action.trim() && (
        <div className={css.field}>
          <span className={css.label}>{t("web.goals.setup.whoApproves")}</span>
          <Picker
            phone={phone}
            label={t("web.goals.setup.whoApproves")}
            value={value.approver}
            invalid={Boolean(approverError)}
            describedBy={approverError ? `${id}-approver-error` : undefined}
            set={(approver) => {
              onChange({ ...value, approver });
            }}
            options={approverOptions}
          />
          {approverError && (
            <p className={css.error} id={`${id}-approver-error`} role="alert">
              {approverError}
            </p>
          )}
        </div>
      )}
    </>
  );
}

export type GoalSetupServerErrors = {
  name?: string;
  outcome?: string;
  due?: string;
  period?: string;
  check?: string;
  checkErrors?: Partial<Record<number, string>>;
  proofErrors?: Partial<Record<number, string>>;
  deciderErrors?: Partial<Record<number, string>>;
  checksGroup?: string;
  constraints?: string;
  cadence?: string;
  budget?: string;
  budgetUnit?: string;
  gate?: string;
  gateApprover?: string;
  offer?: string;
  targets?: Partial<Record<number, string>>;
};

type Errors = GoalSetupServerErrors;

const settingsErrorKeys: readonly (keyof GoalSetupServerErrors)[] = [
  "constraints",
  "cadence",
  "budget",
  "budgetUnit",
  "gate",
  "gateApprover",
  "offer",
];

function hasSettingsError(errors?: GoalSetupServerErrors) {
  return Boolean(
    errors &&
    (settingsErrorKeys.some((key) => errors[key]) ||
      Object.values(errors.targets ?? {}).some(Boolean) ||
      Object.values(errors.proofErrors ?? {}).some(Boolean) ||
      Object.values(errors.deciderErrors ?? {}).some(Boolean)),
  );
}

export function GoalSetupView({
  owner,
  ownerId,
  released,
  today,
  periodToday = today,
  members,
  initialKind = "pass-fail",
  repeats,
  allowRepeating = true,
  allowCheckKinds = true,
  allowGates,
  allowOffer,
  fixedSchedule = false,
  showBudgetUnit = false,
  showSettings,
  initial,
  initialErrors,
  serverErrors,
  serverErrorsVersion = 0,
  submitError,
  pending = false,
  onClearServerError,
  context,
  requireFutureDue,
  phone,
  onClose,
  onAction,
}: {
  owner: string;
  ownerId?: string;
  released: ReadonlySet<string>;
  today: string;
  periodToday?: string;
  members: readonly { id: string; name: string }[];
  initialKind?: CheckKind;
  repeats?: boolean;
  allowRepeating?: boolean;
  allowCheckKinds?: boolean;
  allowGates?: boolean;
  allowOffer?: boolean;
  fixedSchedule?: boolean;
  showBudgetUnit?: boolean;
  showSettings?: boolean;
  initial?: InitialGoalTerms;
  initialErrors?: Errors;
  serverErrors?: GoalSetupServerErrors;
  serverErrorsVersion?: number;
  submitError?: ReactNode;
  pending?: boolean;
  onClearServerError?: (field: keyof GoalSetupServerErrors) => void;
  context?: string;
  requireFutureDue?: boolean;
  phone: boolean;
  onClose: () => void;
  onAction: (
    action: GoalSetupDraft,
    fields: {
      due: Due | null;
      checks: readonly {
        id?: string;
        key?: string;
        formKey?: number;
        draftIndex?: number;
        wording: string;
        proof: string;
        kind: CheckKind;
        targetName?: string;
        unit?: string;
        direction?: "at_most" | "at_least";
        baseline?: string;
        target?: string;
        decider?: string;
        deciderLabel?: string;
      }[];
    },
  ) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const id = useId();
  const ownerKey = ownerId ?? owner;
  const memberOptions = ownerId
    ? [
        { value: ownerId, label: owner },
        ...members
          .filter((member) => member.id !== ownerId)
          .map((member) => ({ value: member.id, label: member.name })),
      ]
    : options([
        owner,
        ...members.map(({ name }) => name).filter((name) => name !== owner),
      ]);
  const showGates = allowGates ?? (!initial && !requireFutureDue);
  const showOffer = allowOffer ?? (!initial && !requireFutureDue);
  const checkKinds =
    allowCheckKinds &&
    !requireFutureDue &&
    isReleased("goal_check_forms", released);
  const errorsRef = useRef<HTMLDivElement>(null);
  const checkCounter = useRef(Math.max(2, (initial?.checks.length ?? 0) + 1));
  const headingRef = useRef<HTMLHeadingElement>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const [nameOverride, setNameOverride] = useState(initial?.title);
  const [editingName, setEditingName] = useState(
    Boolean(initialErrors?.name || serverErrors?.name),
  );
  const [outcome, setOutcome] = useState(initial?.outcome ?? "");
  const name = nameOverride ?? deriveGoalShortName(outcome);
  const [due, setDue] = useState<Due | null>(
    () => initial?.due ?? defaultGoalDue(today),
  );
  const [draft, setDraft] = useState<CheckDraft[]>(() =>
    initial?.checks.length
      ? initial.checks.map((check, index) => ({
          ...blankCheck(index + 1, ownerKey),
          ...check,
          key: index + 1,
          checkKey: check.key,
        }))
      : [
          {
            ...blankCheck(1, ownerKey),
            kind: checkKinds ? initialKind : "pass-fail",
          },
        ],
  );
  const [repeatingState, setRepeating] = useState(
    allowRepeating && !fixedSchedule && !!repeats && !requireFutureDue,
  );
  const repeating = allowRepeating && !fixedSchedule && repeatingState;
  const [period, setPeriod] = useState<Period>(
    (Object.keys(periods) as Period[]).find(
      (value) => periods[value] === initial?.cadence,
    ) ?? "week",
  );
  const [gate, setGate] = useState<GoalGateDraft>({
    action: "",
    approver: ownerKey,
  });
  const [offer, setOffer] = useState(noOffer);
  const [constraints, setConstraints] = useState(initial?.constraints ?? "");
  const [cadence, setCadence] = useState(initial?.cadence ?? "Weekly");
  const [budget, setBudget] = useState(initial?.budget?.toString() ?? "");
  const [budgetUnit, setBudgetUnit] = useState(initial?.budgetUnit ?? "");
  const [invalidCheck, setInvalidCheck] = useState(0);
  const [errors, setErrors] = useState<Errors>(initialErrors ?? {});
  const [settingsOpen, setSettingsOpen] = useState(
    showSettings ||
      (checkKinds && initialKind !== "pass-fail") ||
      hasSettingsError(initialErrors) ||
      hasSettingsError(serverErrors),
  );
  const [detailsStep, setDetailsStep] = useState(
    !initialErrors?.outcome &&
      Boolean(
        settingsOpen ||
        repeating ||
        initialErrors?.name ||
        initialErrors?.due ||
        initialErrors?.period ||
        initialErrors?.check ||
        initialErrors?.checksGroup,
      ),
  );
  const twoStep = phone && !initial;
  const outcomeStep = twoStep && !detailsStep;
  const [lastErrorsVersion, setLastErrorsVersion] =
    useState(serverErrorsVersion);
  if (serverErrorsVersion !== lastErrorsVersion) {
    setLastErrorsVersion(serverErrorsVersion);
    if (serverErrors && Object.values(serverErrors).some(Boolean)) {
      revealErrors(serverErrors);
    }
  }

  function revealErrors(next: Errors) {
    if (hasSettingsError(next)) setSettingsOpen(true);
    if (next.name) setEditingName(true);
    setDetailsStep(!next.outcome);
  }

  function focusError() {
    return requestAnimationFrame(() =>
      errorsRef.current
        ?.querySelector<HTMLElement>('[aria-invalid="true"]')
        ?.focus(),
    );
  }

  useEffect(() => {
    if (!serverErrorsVersion) return;
    const frame = focusError();
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [serverErrorsVersion]);

  function shownError<
    K extends Exclude<
      keyof Errors,
      "targets" | "checkErrors" | "proofErrors" | "deciderErrors"
    >,
  >(field: K) {
    return errors[field] ?? serverErrors?.[field];
  }

  function clearField(field: keyof Errors) {
    setErrors((previous) => ({ ...previous, [field]: undefined }));
    onClearServerError?.(field);
  }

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
      checkErrors: undefined,
      proofErrors: undefined,
      deciderErrors: undefined,
      checksGroup: undefined,
      targets: { ...previous.targets, [key]: undefined },
    }));
    onClearServerError?.("check");
    onClearServerError?.("checkErrors");
    onClearServerError?.("proofErrors");
    onClearServerError?.("deciderErrors");
    onClearServerError?.("checksGroup");
    onClearServerError?.("targets");
  }

  function removeCheck(key: number) {
    setDraft((previous) =>
      previous.length <= 1
        ? previous
        : previous.filter((check) => check.key !== key),
    );
    setErrors((previous) => ({
      ...previous,
      check: undefined,
      checkErrors: undefined,
      proofErrors: undefined,
      deciderErrors: undefined,
      checksGroup: undefined,
      targets: { ...previous.targets, [key]: undefined },
    }));
    onClearServerError?.("check");
    onClearServerError?.("checkErrors");
    onClearServerError?.("proofErrors");
    onClearServerError?.("deciderErrors");
    onClearServerError?.("checksGroup");
    onClearServerError?.("targets");
  }

  function save() {
    const entries = (
      checkKinds || initial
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
      name:
        !name.trim() && (nameOverride !== undefined || outcome.trim())
          ? t("web.goals.setup.nameError")
          : undefined,
      outcome: outcome.trim() ? undefined : t("web.goals.setup.outcomeError"),
      due:
        repeating || fixedSchedule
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
          ? t(
              showBudgetUnit
                ? "web.goals.setup.budgetNeutralError"
                : "web.goals.setup.budgetError",
            )
          : undefined,
      budgetUnit:
        showBudgetUnit && budget.trim() && !budgetUnit.trim()
          ? t("web.goals.setup.budgetUnitError")
          : undefined,
    };
    setErrors(nextErrors);
    setInvalidCheck(Math.max(0, incompleteCheck));
    if (Object.values(nextErrors).some(Boolean)) {
      revealErrors(nextErrors);
      focusError();
      return;
    }
    onAction(
      {
        name: name.trim(),
        outcome: outcome.trim(),
        due: repeating || fixedSchedule ? undefined : (due ?? undefined),
        period: repeating ? period : undefined,
        checks: entries.map((check, index) => ({
          id: check.id ?? "C-" + String(initial ? check.key : index + 1),
          number:
            check.checkKey ?? "C-" + String(initial ? check.key : index + 1),
          title: check.wording.trim(),
          state: "unchecked",
          finding: check.proof.trim(),
          defaultFinding: !check.proof.trim() ? "proof" : undefined,
          summary: "",
          defaultSummary: true,
          decider: check.kind === "judgment" ? check.decider : undefined,
          target:
            check.kind === "target"
              ? {
                  name: check.targetName?.trim() || check.wording.trim(),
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
        cadence: repeating || fixedSchedule ? undefined : cadence,
        budget: budget.trim() ? Number(budget) : undefined,
        budgetUnit:
          showBudgetUnit && budget.trim() && budgetUnit.trim()
            ? budgetUnit.trim()
            : undefined,
        gate: gate.action.trim()
          ? { action: gate.action.trim(), approver: gate.approver }
          : undefined,
        offer: offer === noOffer ? undefined : offer,
      },
      {
        due: fixedSchedule ? null : due,
        checks: entries.map((check) => ({
          id: check.id,
          key: check.checkKey,
          formKey: check.key,
          draftIndex: draft.findIndex((item) => item.key === check.key),
          wording: check.wording.trim(),
          proof: check.proof.trim(),
          kind: check.kind,
          ...(check.kind === "target"
            ? {
                targetName: check.targetName?.trim() || check.wording.trim(),
                unit: check.unit.trim(),
                direction: check.direction,
                baseline: check.baseline.trim(),
                target: check.target.trim(),
              }
            : {}),
          ...(check.kind === "judgment"
            ? {
                decider: check.decider,
                deciderLabel:
                  memberOptions.find((option) => option.value === check.decider)
                    ?.label ?? check.deciderLabel,
              }
            : {}),
        })),
      },
    );
  }

  function changeStep(details: boolean) {
    setDetailsStep(details);
    requestAnimationFrame(() => headingRef.current?.focus());
  }

  function nextStep() {
    if (!outcome.trim()) {
      setErrors((previous) => ({
        ...previous,
        outcome: t("web.goals.setup.outcomeError"),
      }));
      focusError();
      return;
    }
    changeStep(true);
  }

  function editName() {
    if (editingName) {
      finishNameEdit();
      return;
    }
    setEditingName(true);
    requestAnimationFrame(() => nameRef.current?.focus());
  }

  function finishNameEdit() {
    if (name.trim() && !shownError("name")) setEditingName(false);
  }

  function error(
    field: Exclude<
      keyof Errors,
      "targets" | "checkErrors" | "proofErrors" | "deciderErrors"
    >,
  ) {
    const message = shownError(field);
    return message ? (
      <p className={css.error} id={`${id}-${field}-error`} role="alert">
        {message}
      </p>
    ) : undefined;
  }

  function errorProps(
    field: Exclude<
      keyof Errors,
      "targets" | "checkErrors" | "proofErrors" | "deciderErrors"
    >,
  ) {
    const message = shownError(field);
    return {
      "aria-invalid": Boolean(message) || undefined,
      "aria-describedby": message ? `${id}-${field}-error` : undefined,
    };
  }

  const populatedCheckIndices = draft.flatMap((check, index) =>
    check.wording.trim() ? [index] : [],
  );
  const singlePopulatedCheck =
    populatedCheckIndices.length === 1 ? populatedCheckIndices[0] : undefined;

  const title = initial
    ? t("web.goals.setup.editTitle")
    : t("web.goals.setup.newTitle");
  const phoneDetails = twoStep && detailsStep;
  const dateLabel = t("web.goals.setup.due");
  const dateText = (value: Due | null) =>
    value
      ? format.dateTime(value, { month: "long", day: "numeric" })
      : t("web.goals.setup.chooseDueDate");
  const canRepeat = allowRepeating && !requireFutureDue;
  const nameEditor = (
    <div className={[css.field, layout.nameEditor].filter(Boolean).join(" ")}>
      <Input
        dir="auto"
        ref={nameRef}
        aria-label={t("web.goals.setup.titleLabel")}
        value={name}
        onValueChange={(value) => {
          setNameOverride(value);
          clearField("name");
        }}
        onKeyDown={(event) => {
          if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
          event.preventDefault();
          finishNameEdit();
          if (name.trim() && !shownError("name"))
            requestAnimationFrame(() =>
              errorsRef.current
                ?.querySelector<HTMLElement>("[data-edit-short-name]")
                ?.focus(),
            );
        }}
        {...errorProps("name")}
      />
      {error("name")}
    </div>
  );
  const editNameButton = (
    <IconButton
      icon={Pencil}
      label={t("web.goals.setup.editShortName")}
      type="button"
      data-edit-short-name=""
      aria-expanded={editingName}
      onClick={editName}
      disabled={pending}
    />
  );

  const settings = (
    <Disclosure open={settingsOpen} onOpenChange={setSettingsOpen}>
      <DisclosureTrigger>{t("web.goals.setup.moreSettings")}</DisclosureTrigger>
      <DisclosurePanel className={css.form}>
        {draft.map((check, index) => {
          const number = format.number(index + 1, {
            useGrouping: false,
          });
          const targetError =
            errors.targets?.[check.key] ?? serverErrors?.targets?.[check.key];
          const proofError =
            errors.proofErrors?.[check.key] ??
            serverErrors?.proofErrors?.[check.key];
          const deciderError =
            errors.deciderErrors?.[check.key] ??
            serverErrors?.deciderErrors?.[check.key];
          return (
            <fieldset className={css.fields} key={check.key}>
              <legend className={css.label}>
                {t("web.goals.setup.checkNumber", { number })}
                {check.wording.trim() && (
                  <span className={layout.checkCaption}>
                    <bdi>{check.wording.trim()}</bdi>
                  </span>
                )}
              </legend>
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
                  dir="auto"
                  id={`${id}-proof-${String(check.key)}`}
                  value={check.proof}
                  onValueChange={(value) => {
                    updateCheck(check.key, "proof", value);
                  }}
                  placeholder={t("web.goals.setup.proofPlaceholder")}
                  aria-invalid={Boolean(proofError) || undefined}
                  aria-describedby={
                    proofError
                      ? `${id}-proof-error-${String(check.key)}`
                      : undefined
                  }
                />
                {proofError && (
                  <p
                    className={css.error}
                    id={`${id}-proof-error-${String(check.key)}`}
                    role="alert"
                  >
                    {proofError}
                  </p>
                )}
              </div>
              {checkKinds && (
                <>
                  <div className={css.field}>
                    <span className={css.label}>
                      {t("web.goals.setup.kindLabel")}
                    </span>
                    <Picker
                      phone={phone}
                      label={t("web.goals.setup.kindForCheck", {
                        number,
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
                        phone={phone}
                        label={t("web.goals.setup.whoDecides")}
                        value={check.decider}
                        invalid={Boolean(deciderError)}
                        describedBy={
                          deciderError
                            ? `${id}-decider-error-${String(check.key)}`
                            : undefined
                        }
                        set={(value) => {
                          updateCheck(check.key, "decider", value);
                        }}
                        options={
                          check.decider &&
                          !memberOptions.some(
                            (option) => option.value === check.decider,
                          )
                            ? [
                                {
                                  value: check.decider,
                                  label: check.deciderLabel ?? check.decider,
                                },
                                ...memberOptions,
                              ]
                            : memberOptions
                        }
                      />
                      {deciderError && (
                        <p
                          className={css.error}
                          id={`${id}-decider-error-${String(check.key)}`}
                          role="alert"
                        >
                          {deciderError}
                        </p>
                      )}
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
                            phone={phone}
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
                              dir={field === "unit" ? "auto" : undefined}
                              id={`${id}-${field}-${String(check.key)}`}
                              value={check[field]}
                              onValueChange={(value) => {
                                updateCheck(check.key, field, value);
                              }}
                              inputMode={
                                field === "unit" ? undefined : "decimal"
                              }
                              aria-invalid={!!targetError || undefined}
                              aria-describedby={
                                targetError
                                  ? `${id}-target-error-${String(check.key)}`
                                  : undefined
                              }
                            />
                          </div>
                        ))}
                      </div>
                      {targetError && (
                        <p
                          className={css.error}
                          id={`${id}-target-error-${String(check.key)}`}
                          role="alert"
                        >
                          {targetError}
                        </p>
                      )}
                    </>
                  )}
                </>
              )}
            </fieldset>
          );
        })}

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
            onValueChange={(value) => {
              setConstraints(value);
              clearField("constraints");
            }}
            {...errorProps("constraints")}
          />
          {error("constraints")}
        </div>
        {!repeating && !fixedSchedule && (
          <div className={css.field}>
            <span className={css.label}>
              {t("web.goals.setup.updatesLabel")}
            </span>
            <Select
              presentation={phone ? "sheet" : undefined}
              value={cadence}
              onValueChange={(value) => {
                if (typeof value === "string") {
                  setCadence(value);
                  clearField("cadence");
                }
              }}
            >
              <SelectTrigger
                aria-label={t("web.goals.setup.updatesLabel")}
                {...errorProps("cadence")}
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
            {error("cadence")}
          </div>
        )}
        <div className={showBudgetUnit ? layout.checkFields : undefined}>
          <div className={css.field}>
            <label className={css.label} htmlFor={`${id}-budget`}>
              {t.rich(
                showBudgetUnit
                  ? "web.goals.setup.budgetNeutralLabel"
                  : "web.goals.setup.budgetLabel",
                {
                  repeating: repeating ? "yes" : "no",
                  period,
                  opt: (chunks) => (
                    <span className={layout.optional}>{chunks}</span>
                  ),
                },
              )}
            </label>
            <Input
              id={`${id}-budget`}
              inputMode="decimal"
              value={budget}
              onValueChange={(value) => {
                setBudget(value);
                clearField("budget");
                if (!value.trim()) clearField("budgetUnit");
              }}
              {...errorProps("budget")}
            />
            {error("budget")}
          </div>
          {showBudgetUnit && (
            <div className={css.field}>
              <label className={css.label} htmlFor={`${id}-budget-unit`}>
                {t("web.goals.setup.budgetUnitLabel")}
              </label>
              <Input
                dir="auto"
                id={`${id}-budget-unit`}
                value={budgetUnit}
                placeholder={t("web.goals.setup.budgetUnitPlaceholder")}
                onValueChange={(value) => {
                  setBudgetUnit(value);
                  clearField("budgetUnit");
                }}
                {...errorProps("budgetUnit")}
              />
              {error("budgetUnit")}
            </div>
          )}
        </div>
        {showGates && (
          <GoalGateFields
            phone={phone}
            value={gate}
            onChange={(next) => {
              setGate(next);
              clearField("gate");
              clearField("gateApprover");
            }}
            optional
            error={shownError("gate")}
            approverError={shownError("gateApprover")}
            approvers={memberOptions.map((option) => ({
              id: option.value,
              name: option.label,
            }))}
          />
        )}
        {showOffer && (
          <div className={css.field}>
            <span className={css.label}>
              {t("web.goals.setup.offerToMember")}
            </span>
            <Picker
              phone={phone}
              label={t("web.goals.setup.offerToMember")}
              value={offer}
              invalid={Boolean(shownError("offer"))}
              describedBy={
                shownError("offer") ? `${id}-offer-error` : undefined
              }
              set={(value) => {
                setOffer(value);
                clearField("offer");
              }}
              options={[
                {
                  value: noOffer,
                  label: t("web.goals.setup.noOne"),
                },
                ...members
                  .filter(({ id: memberId, name: memberName }) =>
                    ownerId ? memberId !== ownerId : memberName !== owner,
                  )
                  .map(({ id: memberId, name: memberName }) => ({
                    value: memberId,
                    label: memberName,
                  })),
              ]}
            />
            {error("offer")}
          </div>
        )}
      </DisclosurePanel>
    </Disclosure>
  );

  return (
    <Dialog
      open
      presentation="dialog"
      dismissible={!pending}
      onOpenChange={(open) => {
        if (!open && !pending) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        className={layout.dialog}
        layout={phone ? "full" : "divided"}
        ref={errorsRef}
        initialFocus="content"
      >
        <DialogHeader className={layout.header}>
          <div className={layout.titleRow}>
            {phone && (
              <IconButton
                icon={ArrowLeft}
                label={t("web.goals.setup.back")}
                className={layout.back}
                type="button"
                disabled={pending}
                onClick={
                  !twoStep || outcomeStep
                    ? onClose
                    : () => {
                        changeStep(false);
                      }
                }
              />
            )}
            <DialogTitle
              className={layout.title}
              ref={headingRef}
              tabIndex={-1}
            >
              {phoneDetails && name.trim() ? <bdi>{name}</bdi> : title}
            </DialogTitle>
            {phoneDetails && editNameButton}
          </div>
          {initial && context && (
            <DialogDescription>{context}</DialogDescription>
          )}
        </DialogHeader>
        <DialogBody scrollFade className={layout.goalForm}>
          <form
            id={id}
            className={css.form}
            onSubmit={(event) => {
              event.preventDefault();
              if (pending) return;
              if (outcomeStep) nextStep();
              else save();
            }}
            noValidate
          >
            {!phoneDetails && (
              <div className={css.field}>
                <label className={layout.question} htmlFor={`${id}-outcome`}>
                  {t("web.goals.setup.outcomeLabel")}
                </label>
                <Textarea
                  id={`${id}-outcome`}
                  rows={phone ? 5 : 2}
                  size="lg"
                  value={outcome}
                  onValueChange={(value) => {
                    setOutcome(value);
                    clearField("outcome");
                  }}
                  required
                  {...errorProps("outcome")}
                />
                {error("outcome")}
              </div>
            )}
            {phoneDetails && editingName && nameEditor}
            {!twoStep && (name || editingName) && (
              <div className={layout.shortName}>
                {editingName ? (
                  nameEditor
                ) : (
                  <span>
                    {t.rich("web.goals.setup.shortNameDisplay", {
                      value: name,
                      name: (chunks) => (
                        <strong>
                          <bdi>{chunks}</bdi>
                        </strong>
                      ),
                    })}
                  </span>
                )}
                {editNameButton}
              </div>
            )}
            {!outcomeStep && (
              <>
                <fieldset className={css.fields}>
                  <legend className={layout.question}>
                    {t("web.goals.setup.howWillWeKnow")}
                  </legend>
                  {draft.map((check, index) => {
                    const rowError =
                      errors.checkErrors?.[index] ??
                      serverErrors?.checkErrors?.[index];
                    const rowInvalid = Boolean(
                      rowError ||
                      (index === invalidCheck && shownError("check")) ||
                      (index === singlePopulatedCheck &&
                        shownError("checksGroup")),
                    );
                    const describedBy = rowError
                      ? `${id}-check-error-${String(check.key)}`
                      : index === invalidCheck && shownError("check")
                        ? `${id}-check-error`
                        : index === singlePopulatedCheck &&
                            shownError("checksGroup")
                          ? `${id}-checksGroup-error`
                          : undefined;
                    const inputNode = (
                      <Input
                        dir="auto"
                        id={`${id}-check-${String(check.key)}`}
                        aria-label={t("web.goals.setup.checkNumber", {
                          number: format.number(index + 1, {
                            useGrouping: false,
                          }),
                        })}
                        value={check.wording}
                        onValueChange={(value) => {
                          updateCheck(check.key, "wording", value);
                        }}
                        aria-invalid={rowInvalid || undefined}
                        aria-describedby={describedBy}
                      />
                    );
                    return (
                      <div className={css.field} key={check.key}>
                        {initial ? (
                          <div className={layout.checkRow}>
                            {inputNode}
                            <IconButton
                              icon={Trash2}
                              label={t("web.goals.setup.removeCheckNumber", {
                                number: format.number(index + 1, {
                                  useGrouping: false,
                                }),
                              })}
                              type="button"
                              disabled={pending || draft.length <= 1}
                              onClick={() => {
                                removeCheck(check.key);
                              }}
                            />
                          </div>
                        ) : (
                          inputNode
                        )}
                        {rowError && (
                          <p
                            className={css.error}
                            id={`${id}-check-error-${String(check.key)}`}
                            role="alert"
                          >
                            {rowError}
                          </p>
                        )}
                        {index === invalidCheck && error("check")}
                      </div>
                    );
                  })}
                  <Button
                    className={layout.addCheck}
                    variant="ghost"
                    type="button"
                    onClick={() => {
                      const key = checkCounter.current++;
                      setDraft((current) => [
                        ...current,
                        blankCheck(key, ownerKey),
                      ]);
                      requestAnimationFrame(() =>
                        document
                          .getElementById(`${id}-check-${String(key)}`)
                          ?.focus(),
                      );
                    }}
                  >
                    {t("web.goals.setup.addCheck")}
                  </Button>
                  {error("checksGroup")}
                </fieldset>
                {!fixedSchedule && (
                  <div className={css.field}>
                    <span className={layout.dateHeading}>{dateLabel}</span>
                    {repeating ? (
                      <>
                        <div
                          id={`${id}-period`}
                          className={layout.periodPicker}
                        >
                          <Picker
                            phone={phone}
                            label={dateLabel}
                            value={period}
                            invalid={Boolean(shownError("period"))}
                            describedBy={[
                              errorProps("period")["aria-describedby"],
                              `${id}-period-end`,
                            ]
                              .filter(Boolean)
                              .join(" ")}
                            set={(value) => {
                              setPeriod(value);
                              clearField("period");
                            }}
                            options={(Object.keys(periods) as Period[]).map(
                              (value) => ({
                                value,
                                label: t(periodKeys[value]),
                              }),
                            )}
                          />
                        </div>
                        <p id={`${id}-period-end`} className={layout.periodEnd}>
                          {t("web.goals.setup.firstPeriodEnds", {
                            date: dateText(firstPeriodEnd(periodToday, period)),
                          })}
                        </p>
                        {error("period")}
                        <label className={layout.repeats}>
                          <Checkbox
                            checked={repeating}
                            onCheckedChange={(checked) => {
                              setRepeating(checked === true);
                              clearField("period");
                              requestAnimationFrame(() =>
                                document.getElementById(`${id}-due`)?.focus(),
                              );
                            }}
                          >
                            <CheckboxIndicator />
                          </Checkbox>
                          {t("web.goals.setup.repeats")}
                        </label>
                      </>
                    ) : (
                      <DatePicker
                        today={today}
                        value={due}
                        presentation={phone ? "sheet" : "popover"}
                        allowClear={false}
                        onValueChange={(value) => {
                          setDue(value);
                          clearField("due");
                        }}
                        triggerLabel={(value) =>
                          value
                            ? t("web.goals.setup.dueTrigger", {
                                date: dateText(value),
                              })
                            : dateText(value)
                        }
                        triggerChildren={(value) => (
                          <span className={layout.dateValue}>
                            {dateText(value)}
                            <Icon icon={ChevronDown} />
                          </span>
                        )}
                        renderTrigger={
                          <Button
                            id={`${id}-due`}
                            type="button"
                            className={layout.dateTrigger}
                            size="touch"
                            {...errorProps("due")}
                          />
                        }
                        footerExtra={
                          canRepeat
                            ? (close) => (
                                <Button
                                  type="button"
                                  size={phone ? "touch" : "sm"}
                                  variant="ghost"
                                  onClick={() => {
                                    close();
                                    setRepeating(true);
                                    clearField("due");
                                    requestAnimationFrame(() =>
                                      document
                                        .getElementById(`${id}-period`)
                                        ?.querySelector<HTMLElement>(
                                          '[data-slot="select-trigger"]',
                                        )
                                        ?.focus(),
                                    );
                                  }}
                                >
                                  {t("web.goals.setup.repeats")}
                                </Button>
                              )
                            : undefined
                        }
                      />
                    )}
                    {error("due")}
                  </div>
                )}
                {settings}
              </>
            )}
          </form>
        </DialogBody>
        {submitError && (
          <div className={layout.submitError} role="alert">
            {submitError}
          </div>
        )}
        <DialogFooter className={layout.footer}>
          {!phone && (
            <Button
              type="button"
              size="touch"
              disabled={pending}
              onClick={onClose}
            >
              {t("web.goals.decisionShell.cancel")}
            </Button>
          )}
          <Button
            variant="primary"
            size="touch"
            type="submit"
            form={id}
            loading={pending}
            disabled={pending}
          >
            {outcomeStep
              ? t("web.goals.setup.next")
              : initial
                ? t("web.goals.setup.saveChanges")
                : t("web.goals.setup.createGoal")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
