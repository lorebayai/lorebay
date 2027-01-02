"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import type { Translate } from "@lorebay/ui/messages";
import { useEffect, useRef, useState } from "react";
import type { GoalCheckChangeInput, GoalRead } from "../../api/goals";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import {
  GoalChangeReviewDialog,
  type GoalChangeRow,
} from "../../views/spaces/goals/goal-page/goal-change-review-dialog";
import { GoalDropDialogView } from "../../views/spaces/goals/goal-page/goal-drop-dialog";
import {
  GoalSetupView,
  type GoalSetupDraft,
  type GoalSetupServerErrors,
  type InitialGoalCheck,
  type InitialGoalTerms,
} from "../../views/spaces/goals/new-goal/goal-setup-view";
import {
  changeGoalAction,
  dropGoalAction,
  previewDropGoalAction,
  type ChangeGoalActionInput,
} from "../actions/goal";
import { plain } from "./goal-projection";
import { cadenceToApi, mapGoalSetupRefusal } from "./goals-data";

const apiToCadence: Record<string, string> = {
  daily: "Daily",
  weekly: "Weekly",
  two_weeks: "Every two weeks",
  monthly: "Monthly",
};

const apiKindToForm = (check: GoalRead["checks"][number]) =>
  check.target ? "target" : check.decider ? "judgment" : "pass-fail";

const formKindToApi = (kind: "pass-fail" | "target" | "judgment") =>
  kind === "pass-fail" ? "pass_fail" : kind;

function goalToInitialTerms(goal: GoalRead, today: string): InitialGoalTerms {
  const checks: InitialGoalCheck[] = goal.checks.map((check) => ({
    id: check.id,
    key: check.key,
    wording: plain(check.wording),
    proof: check.evidence_needed ? plain(check.evidence_needed) : "",
    kind: apiKindToForm(check),
    targetName: check.target?.name,
    unit: check.target?.unit,
    direction: check.target?.direction,
    baseline: check.target ? String(check.target.baseline) : undefined,
    target: check.target ? String(check.target.target) : undefined,
    decider: check.decider?.id,
    deciderLabel: check.decider?.name,
  }));
  return {
    title: goal.title,
    outcome: plain(goal.terms.outcome),
    due: goal.terms.deadline ?? today,
    checks,
    constraints: goal.terms.constraints ? plain(goal.terms.constraints) : "",
    cadence: apiToCadence[goal.terms.cadence] ?? "Weekly",
    budget: goal.terms.budget?.amount ?? null,
    budgetUnit: goal.terms.budget?.unit ?? "",
  };
}

function sameTarget(a: InitialGoalCheck, b: InitialGoalCheck) {
  return (
    a.targetName === b.targetName &&
    a.unit === b.unit &&
    a.direction === b.direction &&
    a.baseline === b.baseline &&
    a.target === b.target
  );
}

function buildGoalDiff(
  t: Translate,
  goal: GoalRead,
  base: InitialGoalTerms,
  next: InitialGoalTerms,
): {
  patch: Omit<
    ChangeGoalActionInput,
    "namespace" | "space" | "goal" | "version" | "idempotencyKey"
  >;
  rows: GoalChangeRow[];
  submittedFormIndices: number[];
} {
  const none = t("web.goalPages.page.fieldNone");
  const patch: Omit<
    ChangeGoalActionInput,
    "namespace" | "space" | "goal" | "version" | "idempotencyKey"
  > = {};
  const rows: GoalChangeRow[] = [];
  const push = (id: string, label: string, before: string, after: string) => {
    rows.push({ id, label, before: before || none, after: after || none });
  };
  if (next.title.trim() !== base.title.trim()) {
    patch.title = next.title.trim();
    push("title", t("web.goalPages.page.fieldTitle"), base.title, next.title);
  }
  if (next.outcome.trim() !== base.outcome.trim()) {
    patch.outcome = next.outcome.trim();
    push(
      "outcome",
      t("web.goalPages.page.fieldOutcome"),
      base.outcome,
      next.outcome,
    );
  }
  if (next.constraints.trim() !== base.constraints.trim()) {
    patch.constraints = next.constraints.trim() || null;
    push(
      "constraints",
      t("web.goalPages.page.fieldConstraints"),
      base.constraints,
      next.constraints,
    );
  }
  if (goal.kind === "finite") {
    if (next.due !== base.due) {
      patch.due = next.due;
      push("due", t("web.goalPages.page.fieldDue"), base.due, next.due);
    }
    if (next.cadence !== base.cadence) {
      const apiCadence = cadenceToApi[next.cadence];
      if (apiCadence) {
        patch.cadence = apiCadence;
        push(
          "cadence",
          t("web.goalPages.page.fieldCadence"),
          base.cadence,
          next.cadence,
        );
      }
    }
  }
  const baseBudget =
    base.budget !== null
      ? `${String(base.budget)} ${base.budgetUnit ?? ""}`.trim()
      : "";
  const nextBudget =
    next.budget !== null
      ? `${String(next.budget)} ${next.budgetUnit ?? ""}`.trim()
      : "";
  if (baseBudget !== nextBudget) {
    patch.budget =
      next.budget !== null && next.budgetUnit?.trim()
        ? { amount: next.budget, unit: next.budgetUnit.trim() }
        : null;
    push("budget", t("web.goalPages.page.fieldBudget"), baseBudget, nextBudget);
  }
  const baseById = new Map(
    base.checks.flatMap((c) => (c.id ? [[c.id, c] as const] : [])),
  );
  const keptIds = new Set(next.checks.flatMap((c) => (c.id ? [c.id] : [])));
  const removed = base.checks.filter((c) => c.id && !keptIds.has(c.id));
  if (removed.length > 0) {
    patch.remove = removed.flatMap((c) => (c.id ? [c.id] : []));
    for (const check of removed) {
      push(
        `remove:${check.id ?? check.wording}`,
        t("web.goalPages.page.fieldCheck", { key: check.key ?? "" }),
        check.wording,
        t("web.goalPages.page.fieldRemoved"),
      );
    }
  }
  const checks: GoalCheckChangeInput[] = [];
  const submittedFormIndices: number[] = [];
  next.checks.forEach((check, formIndex) => {
    const kind = check.kind ?? "pass-fail";
    if (!check.id) {
      checks.push({
        wording: check.wording.trim(),
        ...(check.proof.trim() ? { evidence_needed: check.proof.trim() } : {}),
        kind: formKindToApi(kind),
        ...(kind === "target" &&
        check.unit &&
        check.direction &&
        check.baseline !== undefined &&
        check.target !== undefined
          ? {
              target: {
                name: check.targetName?.trim() || check.wording.trim(),
                unit: check.unit.trim(),
                direction: check.direction,
                baseline: Number(check.baseline),
                target: Number(check.target),
              },
            }
          : {}),
        ...(kind === "judgment" && check.decider
          ? { decider: check.decider }
          : {}),
      });
      submittedFormIndices.push(formIndex);
      push(
        `add:${String(formIndex)}`,
        t("web.goalPages.page.fieldNewCheck"),
        t("web.goalPages.page.fieldAdded"),
        check.wording,
      );
      return;
    }
    const prev = baseById.get(check.id);
    if (!prev) return;
    const prevKind = prev.kind ?? "pass-fail";
    const diff: GoalCheckChangeInput = { check: check.id };
    let changed = false;
    if (check.wording.trim() !== prev.wording.trim()) {
      diff.wording = check.wording.trim();
      changed = true;
    }
    if (check.proof.trim() !== prev.proof.trim()) {
      diff.evidence_needed = check.proof.trim() || null;
      changed = true;
    }
    if (kind !== prevKind) {
      diff.kind = formKindToApi(kind);
      changed = true;
    }
    if (kind === "target" && (kind !== prevKind || !sameTarget(prev, check))) {
      diff.target = {
        name: check.targetName?.trim() || check.wording.trim(),
        unit: check.unit?.trim() ?? "",
        direction: check.direction ?? "at_most",
        baseline: Number(check.baseline),
        target: Number(check.target),
      };
      changed = true;
    }
    if (
      kind === "judgment" &&
      check.decider &&
      (kind !== prevKind || check.decider !== prev.decider)
    ) {
      diff.decider = check.decider;
      changed = true;
    }
    if (changed) {
      checks.push(diff);
      submittedFormIndices.push(formIndex);
      push(
        `edit:${check.id}`,
        t("web.goalPages.page.fieldCheck", { key: prev.key ?? "" }),
        prev.wording,
        check.wording,
      );
    }
  });
  if (checks.length > 0) patch.checks = checks;
  return { patch, rows, submittedFormIndices };
}

export interface GoalEditDialogProps {
  namespaceId: string;
  spaceId: string;
  goal: GoalRead;
  released: ReadonlySet<string>;
  members: readonly { id: string; name: string }[];
  today: string;
  phone: boolean;
  onClose: () => void;
  onRefresh: () => void;
}

export function GoalEditDialog({
  namespaceId,
  spaceId,
  goal,
  released,
  members,
  today,
  phone,
  onClose,
  onRefresh,
}: GoalEditDialogProps) {
  const t = useTranslations();
  const [baseVersion, setBaseVersion] = useState(goal.terms.version);
  const [baseTerms, setBaseTerms] = useState<InitialGoalTerms>(() =>
    goalToInitialTerms(goal, today),
  );
  const [draftTerms, setDraftTerms] = useState<InitialGoalTerms>(() =>
    goalToInitialTerms(goal, today),
  );
  const [step, setStep] = useState<"edit" | "review">("edit");
  const [formKey, setFormKey] = useState(0);
  const [serverErrors, setServerErrors] = useState<GoalSetupServerErrors>({});
  const [serverErrorsVersion, setServerErrorsVersion] = useState(0);
  const [submitError, setSubmitError] = useState<string>();
  const [versionChanged, setVersionChanged] = useState(false);
  const [loadingLatest, setLoadingLatest] = useState(false);
  const [pending, setPending] = useState(false);
  const [diff, setDiff] = useState<ReturnType<typeof buildGoalDiff>>();
  const inFlight = useRef(false);
  const keyRef = useRef<{ fingerprint: string; key: string } | undefined>(
    undefined,
  );

  function handleFormSubmit(
    action: GoalSetupDraft,
    fields: {
      due: string | null;
      checks: readonly {
        id?: string;
        key?: string;
        wording: string;
        proof: string;
        kind: "pass-fail" | "target" | "judgment";
        targetName?: string;
        unit?: string;
        direction?: "at_most" | "at_least";
        baseline?: string;
        target?: string;
        decider?: string;
        deciderLabel?: string;
      }[];
    },
  ) {
    const next: InitialGoalTerms = {
      title: action.name,
      outcome: action.outcome,
      due: fields.due ?? baseTerms.due,
      checks: fields.checks.map((c) => ({ ...c })),
      constraints: action.constraints,
      cadence: action.cadence ?? baseTerms.cadence,
      budget: action.budget ?? null,
      budgetUnit: action.budgetUnit ?? "",
    };
    setDraftTerms(next);
    const computed = buildGoalDiff(t, goal, baseTerms, next);
    if (computed.rows.length === 0) {
      onClose();
      return;
    }
    setDiff(computed);
    setSubmitError(undefined);
    setServerErrors({});
    setStep("review");
  }

  async function handleConfirm() {
    if (!diff || inFlight.current) return;
    const fingerprint = JSON.stringify({ baseVersion, patch: diff.patch });
    const key =
      keyRef.current?.fingerprint === fingerprint
        ? keyRef.current.key
        : newIdempotencyKey();
    keyRef.current = { fingerprint, key };
    inFlight.current = true;
    setPending(true);
    setSubmitError(undefined);
    try {
      const answer = await changeGoalAction({
        namespace: namespaceId,
        space: spaceId,
        goal: goal.id,
        version: baseVersion,
        ...diff.patch,
        idempotencyKey: key,
      });
      if (answer.ok) {
        keyRef.current = undefined;
        onClose();
        onRefresh();
        return;
      }
      if (answer.code !== "unavailable") keyRef.current = undefined;
      if (answer.code === "goal.version_changed") {
        setVersionChanged(true);
        setSubmitError(t("web.goalPages.page.versionChangedKeepTyped"));
        setStep("edit");
        return;
      }
      const mapped = mapGoalSetupRefusal({
        code: answer.code,
        detail: refusalText(t, answer) ?? answer.detail,
        fieldErrors: answer.fieldErrors,
      });
      const remappedChecks: Partial<Record<number, string>> = {};
      for (const [idxStr, msg] of Object.entries(
        mapped.serverErrors.checkErrors ?? {},
      )) {
        const formIdx = diff.submittedFormIndices[Number(idxStr)];
        if (formIdx !== undefined && msg) remappedChecks[formIdx] = msg;
      }
      setServerErrors({
        ...mapped.serverErrors,
        checkErrors: Object.keys(remappedChecks).length
          ? remappedChecks
          : undefined,
      });
      setServerErrorsVersion((v) => v + 1);
      setSubmitError(mapped.submitError);
      setStep("edit");
    } finally {
      inFlight.current = false;
      setPending(false);
    }
  }

  function loadLatest() {
    setLoadingLatest(true);
    onRefresh();
  }

  if (loadingLatest && goal.terms.version !== baseVersion) {
    const latest = goalToInitialTerms(goal, today);
    setBaseVersion(goal.terms.version);
    setBaseTerms(latest);
    setDraftTerms(latest);
    setVersionChanged(false);
    setLoadingLatest(false);
    setSubmitError(undefined);
    setServerErrors({});
    setFormKey((k) => k + 1);
  }

  if (step === "review" && diff) {
    return (
      <GoalChangeReviewDialog
        goalTitle={goal.title}
        rows={diff.rows}
        pending={pending}
        error={submitError}
        phone={phone}
        onBack={() => {
          setStep("edit");
        }}
        onConfirm={() => {
          void handleConfirm();
        }}
      />
    );
  }

  const staleNotice = versionChanged ? (
    <>
      {t("web.goalPages.page.versionChangedKeepTyped")}{" "}
      <Button
        type="button"
        size="sm"
        disabled={loadingLatest}
        loading={loadingLatest}
        onClick={loadLatest}
      >
        {t("web.goalPages.page.loadLatest")}
      </Button>
    </>
  ) : undefined;

  return (
    <GoalSetupView
      key={formKey}
      owner={goal.owner.name}
      ownerId={goal.owner.id}
      released={released}
      today={today}
      members={members}
      allowRepeating={false}
      allowCheckKinds
      allowGates={false}
      allowOffer={false}
      fixedSchedule={goal.kind === "standing"}
      showBudgetUnit
      showSettings={false}
      initial={draftTerms}
      serverErrors={serverErrors}
      serverErrorsVersion={serverErrorsVersion}
      submitError={staleNotice ?? submitError}
      pending={pending}
      onClearServerError={(field) => {
        setServerErrors((prev) => ({ ...prev, [field]: undefined }));
      }}
      context={`${goal.key} ${goal.title}`}
      phone={phone}
      onClose={onClose}
      onAction={handleFormSubmit}
    />
  );
}

export interface GoalDropDialogProps {
  namespaceId: string;
  spaceId: string;
  goal: GoalRead;
  phone: boolean;
  onClose: () => void;
  onRefresh: () => void;
}

export function GoalDropDialog({
  namespaceId,
  spaceId,
  goal,
  phone,
  onClose,
  onRefresh,
}: GoalDropDialogProps) {
  const t = useTranslations();
  const [reviewedRevision, setReviewedRevision] = useState(goal.revision);
  const [reason, setReason] = useState("");
  const [previewState, setPreviewState] = useState<{
    key: number;
    preview?: string[];
    error?: string;
  }>({ key: -1 });
  const [submitError, setSubmitError] = useState<string>();
  const [changedNotice, setChangedNotice] = useState<string>();
  const [pending, setPending] = useState(false);
  const [waitingRefresh, setWaitingRefresh] = useState(false);
  const inFlight = useRef(false);
  const keyRef = useRef<{ fingerprint: string; key: string } | undefined>(
    undefined,
  );

  const [previewRevision, setPreviewRevision] = useState<number | undefined>(
    goal.revision,
  );
  const [previewRequest, setPreviewRequest] = useState(0);
  const previewLoading = previewState.key !== previewRequest;
  const preview = previewState.preview;
  const previewError = previewState.error;

  if (waitingRefresh && goal.revision !== reviewedRevision) {
    setWaitingRefresh(false);
    setReviewedRevision(goal.revision);
    setPreviewRevision(goal.revision);
    setPreviewRequest((n) => n + 1);
  }

  useEffect(() => {
    let active = true;
    const requestKey = previewRequest;
    void previewDropGoalAction({
      namespace: namespaceId,
      space: spaceId,
      goal: goal.id,
      ...(previewRevision !== undefined ? { revision: previewRevision } : {}),
    }).then((answer) => {
      if (!active) return;
      if (answer.ok) {
        setPreviewState({ key: requestKey, preview: answer.value });
      } else {
        setPreviewState({
          key: requestKey,
          error:
            refusalText(t, answer) ?? t("web.goalPages.page.dropPreviewFailed"),
        });
      }
    });
    return () => {
      active = false;
    };
  }, [namespaceId, spaceId, goal.id, previewRevision, previewRequest, t]);

  async function handleConfirm() {
    const trimmed = reason.trim();
    if (!trimmed || inFlight.current) return;
    const fingerprint = `${String(reviewedRevision)}:${trimmed}`;
    const key =
      keyRef.current?.fingerprint === fingerprint
        ? keyRef.current.key
        : newIdempotencyKey();
    keyRef.current = { fingerprint, key };
    inFlight.current = true;
    setPending(true);
    setSubmitError(undefined);
    try {
      const answer = await dropGoalAction({
        namespace: namespaceId,
        space: spaceId,
        goal: goal.id,
        reason: trimmed,
        revision: reviewedRevision,
        idempotencyKey: key,
      });
      if (answer.ok) {
        keyRef.current = undefined;
        onClose();
        onRefresh();
        return;
      }
      if (answer.code !== "unavailable") keyRef.current = undefined;
      if (answer.code === "goal.version_changed") {
        setChangedNotice(t("web.goalPages.page.dropVersionChanged"));
        setWaitingRefresh(true);
        onRefresh();
        setPreviewRevision(undefined);
        setPreviewRequest((n) => n + 1);
        return;
      }
      setSubmitError(
        refusalText(t, answer) ?? t("web.goalPages.page.decisionUnavailable"),
      );
    } finally {
      inFlight.current = false;
      setPending(false);
    }
  }

  return (
    <GoalDropDialogView
      goalTitle={goal.title}
      reason={reason}
      onReasonChange={(next) => {
        setReason(next);
        setSubmitError(undefined);
      }}
      preview={preview}
      previewLoading={previewLoading}
      previewError={previewError}
      submitError={submitError}
      changedNotice={changedNotice}
      pending={pending}
      phone={phone}
      onClose={onClose}
      onConfirm={() => {
        void handleConfirm();
      }}
    />
  );
}
