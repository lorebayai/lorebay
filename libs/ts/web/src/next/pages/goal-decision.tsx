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
  outcome?: GoalDecisionOutcome;
};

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
  const [preview, setPreview] = useState<GoalConfirmation>();
  const [dialogOutcome, setDialogOutcome] = useState<
    { dialogId: string; outcome: GoalDecisionOutcome } | undefined
  >();
  const [notice, setNotice] = useState<string | undefined>();
  const inFlight = useRef(false);
  const previewing = useRef<string | undefined>(undefined);
  const accepted = useRef<string | undefined>(undefined);
  const [attempt, setAttempt] = useState<Attempt | undefined>();
  const retry = attempt?.outcome?.kind === "unknown" ? attempt : undefined;

  const achievement = achievementRequestFor(goal, reader);
  const currentHasWait = achievement !== undefined || hasGoalBackedWait(goal);
  const activeRequestId = achievement?.request.id;
  const currentChecks = goal.checks.map(({ id, state, wording_version }) => ({
    id,
    state,
    wording_version,
  }));
  const unknownAttemptSuperseded =
    retry &&
    (goal.revision !== retry.payload.reviewedGoalRevision ||
      activeRequestId !== retry.payload.requestId ||
      JSON.stringify(currentChecks) !== JSON.stringify(retry.payload.checks));
  if (unknownAttemptSuperseded) {
    setAttempt(undefined);
    setNotice(t("web.goalPages.page.decisionChanged"));
  }
  const canWrite =
    canActInSpace(space) &&
    Boolean(scene.navigation.permissions?.has("write_content"));
  const canAct = canWrite && goal.owner.id === reader;
  const changed =
    dialogState !== undefined &&
    (!canAct ||
      !currentHasWait ||
      dialogState.revision !== goal.revision ||
      dialogState.requestId !== activeRequestId ||
      JSON.stringify(dialogState.checks) !== JSON.stringify(currentChecks));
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
    previewing.current = undefined;
    setNotice(undefined);
    setPreview(undefined);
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
    previewing.current = undefined;
    setDialogState(undefined);
    setPreview(undefined);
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
      const outcome: GoalDecisionOutcome = {
        kind: "refused",
        message: t("web.goalPages.page.decisionChanged"),
      };
      setDialogOutcome({ dialogId, outcome });
      return outcome;
    }
    if (inFlight.current || accepted.current === dialogId) {
      return {
        kind: "refused",
        message: t("web.goalPages.page.pendingDecision"),
      };
    }
    const samePayload =
      retry && JSON.stringify(retry.payload) === JSON.stringify(payload);
    if (
      retry &&
      retry.payload.requestId === payload.requestId &&
      !samePayload
    ) {
      const outcome: GoalDecisionOutcome = {
        kind: "refused",
        message: t("web.goalPages.page.retryPendingDecision"),
      };
      setDialogOutcome({ dialogId, outcome });
      refresh();
      return outcome;
    }
    const key = samePayload ? retry.key : newIdempotencyKey();
    setDialogOutcome(undefined);
    setAttempt({ payload, key, pending: true });
    inFlight.current = true;
    const target = {
      namespace: namespaceId,
      space: scene.spaceId,
      goal: goal.id,
      request: payload.requestId,
      reviewedGoalRevision: payload.reviewedGoalRevision,
      checks: payload.checks,
      idempotencyKey: key,
    };
    const req =
      payload.kind === "confirm"
        ? confirmGoalAction({
            ...target,
            requestRevision: payload.requestRevision,
            passes: payload.passes,
          })
        : notYetGoalAction({ ...target, reason: payload.reason });
    const answer = await req.catch(() => undefined);
    inFlight.current = false;
    if (answer?.ok) {
      accepted.current = dialogId;
      setAttempt(undefined);
      closeDialog();
      refresh();
      return undefined;
    }
    const outcome = classifyFailure(answer);
    setDialogOutcome({ dialogId, outcome });
    setAttempt(
      outcome.kind === "unknown"
        ? { payload, key, pending: false, outcome }
        : undefined,
    );
    return outcome;
  }
  async function openConfirm() {
    if (!currentHasWait || !canAct || inFlight.current || previewing.current)
      return;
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
    previewing.current = sentDialog;
    const answer = await previewConfirmGoalAction({
      namespace: namespaceId,
      space: scene.spaceId,
      goal: goal.id,
      ...(activeRequestId ? { request: activeRequestId } : {}),
    }).catch(() => undefined);
    if (previewing.current !== sentDialog) return;
    previewing.current = undefined;
    if (!answer?.ok) {
      closeDialog();
      setNotice(classifyFailure(answer).message);
      return;
    }
    if (
      retry?.payload.kind === "confirm" &&
      retry.payload.requestId === activeRequestId &&
      retry.payload.requestRevision !== answer.value.revision
    )
      setAttempt(undefined);
    setPreview(answer.value);
  }

  const savedNotYet =
    !unknownAttemptSuperseded &&
    retry?.payload.kind === "not-yet" &&
    retry.payload.requestId === activeRequestId
      ? { reason: retry.payload.reason, outcome: retry.outcome }
      : undefined;
  const currentOutcome =
    dialogOutcome?.dialogId === dialogId
      ? dialogOutcome.outcome
      : savedNotYet?.outcome;
  const reviewed = {
    requestId: activeRequestId,
    reviewedGoalRevision: dialogRevision,
    checks: dialogState?.checks ?? currentChecks,
  };
  const confirmRefusal = (
    <DecisionShell
      title={t("web.goals.confirmAchieved.title")}
      context={goal.title}
      phone={phone}
      onClose={closeDialog}
      actions={<Cancel phone={phone} onClick={closeDialog} />}
    >
      <Notice role="status">
        {changed
          ? t("web.goalPages.page.decisionChanged")
          : t("web.goalPages.page.decisionUnavailable", { brand: t("brand") })}
      </Notice>
    </DecisionShell>
  );
  const decisionDialog = (
    <>
      {changed && dialog?.kind === "confirm" && confirmRefusal}
      {!changed && dialog?.kind === "confirm" && preview && (
        <ConfirmAchievedView
          key={`${dialogId}:${String(preview.revision)}`}
          {...scene}
          webBase={webBase}
          goalKey={goal.key}
          goalId={goal.id}
          subject={{
            spaceId: scene.spaceId,
            goalId: goal.id,
            goalKey: goal.key,
            revision: preview.revision,
            ...(requestsOn && achievement
              ? { kind: "request", requestId: achievement.request.id }
              : { kind: "goal" }),
          }}
          authority={{ confirm: canAct, notYet: canAct }}
          context={`${goal.key} ${goal.title}`}
          agent={goal.pursuer?.agent.name ?? ""}
          preview={preview}
          retryOnUnknown
          phone={phone}
          fallback={confirmRefusal}
          onClose={closeDialog}
          onConfirm={({ passes }) =>
            sendDecision({
              ...reviewed,
              kind: "confirm",
              requestRevision: preview.revision,
              passes: [...passes],
            })
          }
          onNotYet={({ reason }) =>
            sendDecision({
              ...reviewed,
              kind: "not-yet",
              reason,
            })
          }
        />
      )}
      {dialog?.kind === "not-yet" && (
        <ReasonDecision
          key={dialogId}
          title={t("web.goals.confirmAchieved.notYetTitle")}
          context={`${goal.key} ${goal.title}`}
          label={t("web.goals.confirmAchieved.whatRemains")}
          submit={t("web.goals.confirmAchieved.keepGoalOpen")}
          initialReason={savedNotYet?.reason}
          hint={
            goal.pursuer
              ? t("web.goals.confirmAchieved.notYetHint", {
                  agent: `\u2068${goal.pursuer.agent.name}\u2069`,
                })
              : undefined
          }
          phone={phone}
          disabled={
            changed ||
            (attempt?.pending && attempt.payload.requestId === activeRequestId)
          }
          onClose={closeDialog}
          onSend={(reason) => {
            void sendDecision({
              ...reviewed,
              kind: "not-yet",
              reason,
            });
          }}
        >
          {changed ? (
            <Notice role="status">
              {t("web.goalPages.page.decisionChanged")}
            </Notice>
          ) : (
            <GoalDecisionNotice outcome={currentOutcome} />
          )}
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
