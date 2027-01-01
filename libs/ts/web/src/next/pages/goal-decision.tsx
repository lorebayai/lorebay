"use client";

import { useTranslations } from "#translator";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { Notice } from "@lorebay/ui/notice";
import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
import type { GoalConfirmation } from "../../api/goal-confirmation";
import { isReleased } from "../../capabilities";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { basedRouteHref } from "../../shell/route-navigation";
import {
  ConfirmAchievedView,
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
import { useDecisionOutcomes } from "./request-held";
import { canActInSpace } from "./task-projection";

type CheckSnap = { id: string; state: string; wording_version: number };
type DecisionPayload =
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
  const decisions = useDecisionOutcomes(namespaceId);

  const achievement = achievementRequestFor(goal, reader);
  const currentHasWait = achievement !== undefined || hasGoalBackedWait(goal);
  const activeRequestId = achievement?.request.id;
  const currentChecks = goal.checks.map(({ id, state, wording_version }) => ({
    id,
    state,
    wording_version,
  }));
  const lockId = activeRequestId ?? `goal:${goal.id}`;
  const outcomeId = activeRequestId
    ? undefined
    : `${lockId}:${String(goal.revision)}`;
  const decisionStatus = decisions.outcome(outcomeId ?? lockId);
  const locked = decisions.locked(lockId);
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
    if (inFlight.current || locked) {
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
  async function sendDecision(
    payload: DecisionPayload,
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
    const key = newIdempotencyKey();
    setDialogOutcome(undefined);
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
    try {
      const answer = await decisions.run(
        lockId,
        key,
        () =>
          payload.kind === "confirm"
            ? confirmGoalAction({
                ...target,
                requestRevision: payload.requestRevision,
                passes: payload.passes,
              })
            : notYetGoalAction({ ...target, reason: payload.reason }),
        outcomeId,
      );
      if (answer === "accepted" || answer?.ok) {
        accepted.current = dialogId;
        closeDialog();
        refresh();
        return;
      }
      const heldStatus = decisions.status(outcomeId ?? lockId);
      const outcome: GoalDecisionOutcome =
        heldStatus === "unverifiable"
          ? {
              kind: "unknown",
              reload: true,
              message:
                decisions.message(outcomeId ?? lockId) ??
                t("web.goalPages.page.decisionUnavailable", {
                  brand: t("brand"),
                }),
            }
          : {
              kind: "refused",
              message:
                (answer
                  ? refusalText(t, answer)
                  : decisions.message(outcomeId ?? lockId)) ??
                t("web.goalPages.page.decisionUnavailable", {
                  brand: t("brand"),
                }),
            };
      setDialogOutcome({ dialogId, outcome });
      refresh();
      return outcome;
    } finally {
      inFlight.current = false;
    }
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
      setNotice(
        refusalText(t, answer ?? {}) ??
          t("web.goalPages.page.decisionUnavailable", { brand: t("brand") }),
      );
      return;
    }
    setPreview(answer.value);
  }

  const currentOutcome =
    dialogOutcome?.dialogId === dialogId ? dialogOutcome.outcome : undefined;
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
          decisionStatus={decisionStatus}
          decisionLocked={locked}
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
          hint={
            goal.pursuer
              ? t("web.goals.confirmAchieved.notYetHint", {
                  agent: `\u2068${goal.pursuer.agent.name}\u2069`,
                })
              : undefined
          }
          phone={phone}
          disabled={changed || locked}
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
            <OutcomeLine outcome={decisionStatus ?? currentOutcome} />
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
    decisionStatus,
    decisionLocked: locked,
    setNotice,
    canWrite,
    canAct,
    currentHasWait,
    achievement,
    claimedCount,
  };
}
