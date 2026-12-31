"use client";

import { useTranslations } from "#translator";
import { Notice } from "@lorebay/ui/notice";
import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
import type { GoalConfirmation } from "../../api/goal-confirmation";
import { isReleased } from "../../capabilities";
import {
  newIdempotencyKey,
  refusalText,
  type ActionResult,
} from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { basedRouteHref } from "../../shell/route-navigation";
import {
  ConfirmAchievedView,
  GoalDecisionNotice,
  type GoalDecisionOutcome,
} from "../../views/spaces/goals/confirm-achieved/confirm-achieved-view";
import { ReasonDecision } from "../../views/spaces/goals/confirm-achieved/reason-decision";
import {
  Cancel,
  DecisionShell,
} from "../../views/spaces/goals/decision-shell/decision-shell";
import type { GoalDialog } from "../../views/spaces/goals/goal-page/goal-model";
import type { GoalClientProps } from "./goal-client";
import {
  confirmGoalAction,
  notYetGoalAction,
  previewConfirmGoalAction,
} from "../actions/goal";
import { achievementRequestFor, hasGoalBackedWait } from "./goal-projection";
import { refreshErrorCodes } from "./request-decision";
import { canActInSpace } from "./task-projection";

const goalRefreshCodes = new Set([
  ...refreshErrorCodes,
  "goal.check_changed",
  "goal.state_invalid",
  "goal.not_ready",
  "space.held",
  "space.archived",
]);

type CheckSnap = { id: string; state: string; wording_version: number };
type RetryPayload =
  | {
      kind: "confirm";
      requestId?: string;
      reviewedGoalRevision: number;
      requestRevision: number;
      checks: CheckSnap[];
      passes: string[];
    }
  | {
      kind: "not-yet";
      requestId?: string;
      reviewedGoalRevision: number;
      checks: CheckSnap[];
      reason: string;
    };

type Attempt = {
  payload: RetryPayload;
  key: string;
  pending: boolean;
  dialogId: string;
  outcome?: GoalDecisionOutcome;
};

function samePayload(a: RetryPayload, b: RetryPayload): boolean {
  if (a.kind !== b.kind || a.requestId !== b.requestId) return false;
  if (a.reviewedGoalRevision !== b.reviewedGoalRevision) return false;
  if (JSON.stringify(a.checks) !== JSON.stringify(b.checks)) return false;
  if (a.kind === "confirm" && b.kind === "confirm") {
    return (
      a.requestRevision === b.requestRevision &&
      JSON.stringify(a.passes) === JSON.stringify(b.passes)
    );
  }
  return a.kind === "not-yet" && b.kind === "not-yet" && a.reason === b.reason;
}

export function useGoalDecision(
  {
    namespaceId,
    scene,
    webBase,
    reader,
    space,
    goal,
    stepUpToken,
  }: Omit<GoalClientProps, "clock" | "inboxNoticeHref">,
  phone: boolean,
) {
  const t = useTranslations();
  const router = useRouter();
  const refresh = useAppRefresh();
  const [dialogState, setDialogState] = useState<
    | {
        id: string;
        revision: number;
        requestId?: string;
        checks: CheckSnap[];
        dialog: GoalDialog;
      }
    | undefined
  >();
  const dialog = dialogState?.dialog;
  const dialogId = dialogState?.id ?? "";
  const dialogRevision = dialogState?.revision ?? goal.revision;
  const [previewState, setPreviewState] = useState<
    { dialogId: string; value: GoalConfirmation } | undefined
  >();
  const [dialogOutcome, setDialogOutcome] = useState<
    { dialogId: string; outcome: GoalDecisionOutcome } | undefined
  >();
  const [notice, setNotice] = useState<string | undefined>();
  const inFlight = useRef(false);
  const accepted = useRef<string | undefined>(undefined);
  const [attempt, setAttempt] = useState<Attempt | undefined>();
  const preview =
    previewState?.dialogId === dialogId ? previewState.value : undefined;

  const currentAchievement = achievementRequestFor(goal, reader);
  const currentHasWait =
    currentAchievement !== undefined || hasGoalBackedWait(goal);
  const activeRequestId = currentAchievement?.request.id;
  const currentChecks = goal.checks.map(({ id, state, wording_version }) => ({
    id,
    state,
    wording_version,
  }));
  const unknownAttemptSuperseded =
    attempt !== undefined &&
    !attempt.pending &&
    attempt.outcome?.kind === "unknown" &&
    (goal.revision !== attempt.payload.reviewedGoalRevision ||
      activeRequestId !== attempt.payload.requestId ||
      JSON.stringify(currentChecks) !== JSON.stringify(attempt.payload.checks));
  if (unknownAttemptSuperseded) {
    setAttempt(undefined);
    setNotice(t("web.goalPages.page.decisionChanged"));
  }
  const changed =
    dialogState !== undefined &&
    (dialogState.revision !== goal.revision ||
      dialogState.requestId !== activeRequestId ||
      JSON.stringify(dialogState.checks) !== JSON.stringify(currentChecks));

  const canWrite =
    canActInSpace(space) &&
    Boolean(scene.navigation.permissions?.has("write_content"));
  const canAct = canWrite && goal.owner.id === reader;
  const achievement = currentAchievement;
  const claimedCount = goal.checks.filter(
    (c) => c.state === "claimed_pass",
  ).length;
  const requestsOn = isReleased(
    "achievement_requests",
    scene.navigation.released,
  );
  function openDialog(next: GoalDialog) {
    if (inFlight.current) {
      setNotice(t("web.goalPages.page.pendingDecision"));
      return undefined;
    }
    const nextId = newIdempotencyKey();
    setNotice(undefined);
    setPreviewState(undefined);
    setDialogOutcome(undefined);
    setDialogState({
      id: nextId,
      revision: goal.revision,
      requestId: activeRequestId,
      checks: currentChecks,
      dialog: next,
    });
    return nextId;
  }
  function closeDialog() {
    setDialogState(undefined);
    setPreviewState(undefined);
    setDialogOutcome(undefined);
  }
  function classifyFailure(
    result: Extract<ActionResult, { ok: false }> | undefined,
  ): GoalDecisionOutcome {
    if (!result || result.code === "unavailable") {
      refresh();
      return {
        kind: "unknown",
        message: t("web.goalPages.page.decisionUnknown"),
      };
    }
    if (goalRefreshCodes.has(result.code)) refresh();
    return {
      kind: "refused",
      message:
        refusalText(t, result) ??
        t("web.goalPages.page.decisionUnavailable", { brand: t("brand") }),
    };
  }
  async function sendDecision(
    payload: RetryPayload,
  ): Promise<GoalDecisionOutcome | undefined> {
    if (!canAct || changed || !currentHasWait) {
      return {
        kind: "refused",
        message: t("web.goalPages.page.decisionChanged"),
      };
    }
    if (inFlight.current || accepted.current === dialogId) {
      return {
        kind: "refused",
        message: t("web.goalPages.page.pendingDecision"),
      };
    }
    if (
      attempt?.outcome?.kind === "unknown" &&
      attempt.payload.requestId === payload.requestId &&
      !samePayload(attempt.payload, payload)
    ) {
      const outcome: GoalDecisionOutcome = {
        kind: "refused",
        message: t("web.goalPages.page.retryPendingDecision"),
      };
      setDialogOutcome({ dialogId, outcome });
      refresh();
      return outcome;
    }
    const key =
      attempt?.outcome?.kind === "unknown" &&
      samePayload(attempt.payload, payload)
        ? attempt.key
        : newIdempotencyKey();
    const currentDialog = dialogId;
    setDialogOutcome(undefined);
    setAttempt({ payload, key, pending: true, dialogId: currentDialog });
    inFlight.current = true;
    const req =
      payload.kind === "confirm"
        ? confirmGoalAction({
            namespace: namespaceId,
            space: scene.spaceId,
            goal: goal.id,
            request: payload.requestId,
            reviewedGoalRevision: payload.reviewedGoalRevision,
            requestRevision: payload.requestRevision,
            checks: payload.checks,
            passes: payload.passes,
            idempotencyKey: key,
          })
        : notYetGoalAction({
            namespace: namespaceId,
            space: scene.spaceId,
            goal: goal.id,
            request: payload.requestId,
            reason: payload.reason,
            reviewedGoalRevision: payload.reviewedGoalRevision,
            checks: payload.checks,
            idempotencyKey: key,
          });
    const answer = await req.catch(() => undefined);
    inFlight.current = false;
    if (answer?.ok) {
      accepted.current = currentDialog;
      setAttempt(undefined);
      setDialogState((current) =>
        current?.id === currentDialog ? undefined : current,
      );
      setPreviewState((current) =>
        current?.dialogId === currentDialog ? undefined : current,
      );
      setDialogOutcome((current) =>
        current?.dialogId === currentDialog ? undefined : current,
      );
      refresh();
      return undefined;
    }
    const outcome = classifyFailure(answer);
    setDialogOutcome({ dialogId: currentDialog, outcome });
    setAttempt(
      outcome.kind === "unknown"
        ? { payload, key, pending: false, dialogId: currentDialog, outcome }
        : undefined,
    );
    return outcome;
  }
  async function openConfirm() {
    if (!currentHasWait || !canAct || inFlight.current) return;
    if (claimedCount > 0) {
      if (stepUpToken) {
        const href = basedRouteHref(webBase, "request_link", {
          token: stepUpToken,
        });
        if (href) {
          router.push(href);
          return;
        }
      }
      setNotice(
        t("web.goalPages.page.decisionUnavailable", { brand: t("brand") }),
      );
      return;
    }
    const sentDialog = openDialog({ kind: "confirm" });
    if (!sentDialog) return;
    const answer = await previewConfirmGoalAction({
      namespace: namespaceId,
      space: scene.spaceId,
      goal: goal.id,
      ...(activeRequestId ? { request: activeRequestId } : {}),
    }).catch(() => undefined);
    if (answer?.ok) {
      if (
        attempt &&
        !attempt.pending &&
        attempt.outcome?.kind === "unknown" &&
        attempt.payload.kind === "confirm" &&
        attempt.payload.requestId === activeRequestId &&
        attempt.payload.requestRevision !== answer.value.revision
      ) {
        setAttempt(undefined);
      }
      setPreviewState((current) =>
        current?.dialogId === sentDialog
          ? current
          : { dialogId: sentDialog, value: answer.value },
      );
      return;
    }
    setDialogState((current) =>
      current?.id === sentDialog ? undefined : current,
    );
    setNotice(classifyFailure(answer).message);
  }

  const savedNotYetOutcome =
    !unknownAttemptSuperseded &&
    attempt &&
    !attempt.pending &&
    attempt.outcome?.kind === "unknown" &&
    attempt.payload.kind === "not-yet" &&
    attempt.payload.requestId === activeRequestId
      ? attempt.outcome
      : undefined;
  const savedNotYetReason =
    !unknownAttemptSuperseded &&
    attempt &&
    !attempt.pending &&
    attempt.outcome?.kind === "unknown" &&
    attempt.payload.kind === "not-yet" &&
    attempt.payload.requestId === activeRequestId
      ? attempt.payload.reason
      : undefined;
  const currentOutcome =
    dialogOutcome?.dialogId === dialogId
      ? dialogOutcome.outcome
      : dialog?.kind === "not-yet"
        ? savedNotYetOutcome
        : undefined;

  const decisionDialog = (
    <>
      {changed &&
        (dialog?.kind === "confirm" || dialog?.kind === "not-yet") && (
          <DecisionShell
            title={
              dialog.kind === "confirm"
                ? t("web.goals.confirmAchieved.title")
                : t("web.goals.confirmAchieved.notYetTitle")
            }
            context={goal.title}
            phone={phone}
            onClose={closeDialog}
            actions={<Cancel phone={phone} onClick={closeDialog} />}
          >
            <Notice role="status">
              {t("web.goalPages.page.decisionChanged")}
            </Notice>
          </DecisionShell>
        )}
      {!changed && dialog?.kind === "confirm" && currentHasWait && preview && (
        <ConfirmAchievedView
          key={`${dialogId}:${String(preview.revision)}`}
          {...scene}
          webBase={webBase}
          goalKey={goal.key}
          goalId={goal.id}
          subject={
            requestsOn && achievement
              ? {
                  kind: "request",
                  requestId: achievement.request.id,
                  spaceId: scene.spaceId,
                  goalId: goal.id,
                  goalKey: goal.key,
                  revision: preview.revision,
                }
              : {
                  kind: "goal",
                  spaceId: scene.spaceId,
                  goalId: goal.id,
                  goalKey: goal.key,
                  revision: preview.revision,
                }
          }
          authority={{ confirm: canAct, notYet: canAct }}
          context={`${goal.key} ${goal.title}`}
          agent={goal.pursuer?.agent.name ?? ""}
          preview={preview}
          retryOnUnknown
          phone={phone}
          fallback={
            <DecisionShell
              title={t("web.goals.confirmAchieved.title")}
              context={`${goal.key} ${goal.title}`}
              phone={phone}
              onClose={closeDialog}
              actions={<Cancel phone={phone} onClick={closeDialog} />}
            >
              <Notice role="status">
                {t("web.goalPages.page.decisionUnavailable", {
                  brand: t("brand"),
                })}
              </Notice>
            </DecisionShell>
          }
          onClose={closeDialog}
          onConfirm={({ passes }) =>
            sendDecision({
              kind: "confirm",
              requestId: activeRequestId,
              reviewedGoalRevision: dialogRevision,
              requestRevision: preview.revision,
              checks: dialogState?.checks ?? currentChecks,
              passes: [...passes],
            })
          }
          onNotYet={({ reason }) =>
            sendDecision({
              kind: "not-yet",
              requestId: activeRequestId,
              reviewedGoalRevision: dialogRevision,
              checks: dialogState?.checks ?? currentChecks,
              reason,
            })
          }
        />
      )}
      {!changed && dialog?.kind === "not-yet" && currentHasWait && (
        <ReasonDecision
          key={dialogId}
          title={t("web.goals.confirmAchieved.notYetTitle")}
          context={`${goal.key} ${goal.title}`}
          label={t("web.goals.confirmAchieved.whatRemains")}
          submit={t("web.goals.confirmAchieved.keepGoalOpen")}
          initialReason={savedNotYetReason}
          hint={
            goal.pursuer
              ? t("web.goals.confirmAchieved.notYetHint", {
                  agent: `\u2068${goal.pursuer.agent.name}\u2069`,
                })
              : undefined
          }
          phone={phone}
          disabled={
            attempt?.pending && attempt.payload.requestId === activeRequestId
          }
          onClose={closeDialog}
          onSend={(reason) => {
            void sendDecision({
              kind: "not-yet",
              requestId: activeRequestId,
              reviewedGoalRevision: dialogRevision,
              checks: dialogState?.checks ?? currentChecks,
              reason,
            });
          }}
        >
          <GoalDecisionNotice outcome={currentOutcome} />
        </ReasonDecision>
      )}
    </>
  );
  return {
    openDialog,
    closeDialog,
    openConfirm,
    dialog,
    decisionDialog,
    notice,
    setNotice,
    canWrite,
    canAct,
    currentHasWait,
    achievement,
    claimedCount,
  };
}
