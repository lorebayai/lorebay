"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  isTextRead,
  ReadFirstButton,
  showRest,
  TextEnd,
} from "@lorebay/ui/read-first";
import type { Translate } from "@lorebay/ui/messages";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { ReasonForm } from "../waiting-on-you/decision-reason";
import { GoalProposal } from "../waiting-on-you/review-evidence";
import { channelWords } from "../goal-outcome";
import { initials } from "../../../people/members/model";
import type {
  GoalDecisionStepUpModel,
  RuleStepUpCardState,
  RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { Receipt } from "./step-up-view";
import {
  resolveDeclineError,
  SheetActions,
  StepUpConfirmationForm,
  StepUpRefusal,
  StepUpShell,
  useRequestFactRows,
  useStepUpCardFocus,
} from "./step-up-shell";
import cardCss from "./rule-step-up.module.css";

function titleFor(t: Translate, model: GoalDecisionStepUpModel): string {
  const goal = model.target.title;
  if (model.kind === "goal-proposal") {
    return t("web.goalStepUp.approveProposalTitle", { goal });
  }
  if (model.isDrop) {
    return t("web.goalStepUp.dropGoalTitle", { goal });
  }
  if (model.isReversal) {
    return t("web.goalStepUp.reviewReversalTitle", { goal });
  }
  return t("web.goalStepUp.approveChangeTitle", { goal });
}

function receiptTitleFor(
  t: Translate,
  model: GoalDecisionStepUpModel,
  decision: string,
): string {
  if (decision === "approve_goal") {
    if (model.isDrop) return t("web.goalStepUp.goalDropped");
    if (model.kind === "goal-proposal")
      return t("web.goalStepUp.proposalApproved");
    return t("web.goalStepUp.changeApproved");
  }
  if (model.isReversal) return t("web.goalStepUp.changeDismissed");
  return t("web.goalStepUp.proposalDeclined");
}

export function GoalStepUpDecisionView({
  model,
  phone,
  online,
  refreshFailed,
  signInNotice,
  decisionStatus,
  navigation,
  card,
  onApprove,
  onDecline,
  onMode,
  onPassword,
  onClearError,
  onRetryOnline,
  onReload,
}: {
  model: GoalDecisionStepUpModel;
  phone: boolean;
  online: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  decisionStatus?: WriteOutcome;
  navigation: RouteNavigation;
  card: RuleStepUpCardState;
  onApprove: () => void;
  onDecline: (reason?: string) => void;
  onMode: (mode: RuleStepUpCardState["mode"]) => void;
  onPassword: (value: string) => void;
  onClearError: () => void;
  onRetryOnline?: () => void;
  onReload?: () => void;
}) {
  const t = useTranslations();
  const pending = model.status === "pending";
  const { bindCard, pendingFocusRef } = useStepUpCardFocus(
    [{ id: model.requestId, kind: pending ? "open" : "decided" }],
    { [model.requestId]: card },
  );
  const disabled = !online || card.pending;
  const detailRows = useRequestFactRows(model.opener, model.hears);
  const resolution = model.resolution;
  const move = (target: "confirm" | "decline" | "continue" | "settled") => {
    pendingFocusRef.current = { changeId: model.requestId, target };
  };
  const subtitle =
    model.kind === "goal-proposal" &&
    model.proposalVersion >= 2 &&
    model.review?.kind !== "goal-terms"
      ? t("web.goalStepUp.proposalVersion", { version: model.proposalVersion })
      : undefined;
  const readKey = `${model.requestId}:${String(model.proposalVersion)}:${model.editHash ?? ""}`;
  const goalReview = model.review?.kind === "goal" ? model.review : undefined;
  const proposer = goalReview?.change.proposed_by;
  const claim =
    goalReview && proposer && goalReview.change.rationale.trim() ? (
      <p className={cardCss.batchFollows}>
        {t.rich("web.goalStepUp.agentClaimLabel", {
          agent: proposer.agent.name,
          text: goalReview.change.rationale,
          strong: (chunks) => <strong>{chunks}</strong>,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
          q: (chunks) => <q dir="auto">{chunks}</q>,
        })}
      </p>
    ) : undefined;
  const declineDetail =
    resolution &&
    resolution.decision === "decline_goal" &&
    resolution.outcome !== "Declined" &&
    resolution.outcome !== "Dismissed"
      ? resolution.outcome
      : undefined;

  return (
    <StepUpShell
      model={model}
      kind="goal-decision"
      hideAskerPrefix={model.isReversal}
      isReversal={model.isReversal}
      title={titleFor(t, model)}
      subtitle={subtitle}
      online={online}
      allDecided={!pending}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      navigation={navigation}
      onRetryOnline={onRetryOnline}
    >
      {(model.status !== "withdrawn" || card.refusal) && (
        <div ref={bindCard(model.requestId)} className={cardCss.change}>
          {pending && model.readOnly && (
            <Notice tone="warning">{t("web.goalStepUp.readOnlyNotice")}</Notice>
          )}
          {model.review && model.status !== "withdrawn" && (
            <GoalProposal
              review={model.review}
              headingLevel={2}
              proposalVersion={
                model.review.kind === "goal-terms"
                  ? model.proposalVersion
                  : undefined
              }
              sheet={
                model.review.kind === "goal"
                  ? { why: claim, claim: model.review.change.rationale }
                  : undefined
              }
            />
          )}
          {pending && !model.readOnly && <TextEnd textKey={readKey} />}
          {pending && detailRows.length > 0 && (
            <FactList variant="sheet" facts={detailRows} />
          )}
          <StepUpRefusal refusal={card.refusal} onReload={onReload} />
          <OutcomeLine
            outcome={
              resolution && decisionStatus?.kind === "accepted"
                ? undefined
                : decisionStatus
            }
          />
          {!pending ? (
            resolution ? (
              <Receipt
                live
                tone={
                  resolution.decision === "approve_goal" ? "success" : "info"
                }
                receipt={{
                  title: receiptTitleFor(t, model, resolution.decision),
                  actor: resolution.by
                    ? {
                        name: resolution.by.name,
                        initials: initials(resolution.by.name),
                      }
                    : undefined,
                  channel: channelWords(t, resolution),
                  time: model.time,
                  dateTime: model.decidedAt ?? undefined,
                  detail: declineDetail,
                }}
              />
            ) : model.status === "withdrawn" ? null : (
              <Notice tone="stale" title={t("web.stepUp.decidedStale")}>
                {model.reason || undefined}
              </Notice>
            )
          ) : model.readOnly || refreshFailed ? null : card.mode ===
              "declining" && !model.isReversal ? (
            <ReasonForm
              form={{
                label: t("web.goalStepUp.whyDecline"),
                variant: "optional",
                options: [],
                submit: t("web.goalStepUp.declineProposal"),
                cancelLabel: t("web.stepUp.back"),
              }}
              phone={phone}
              actionSize="page-action"
              footer={SheetActions}
              focused={{ disabled, focusOnOpen: true }}
              disabled={disabled}
              error={resolveDeclineError(t, card.declineError)}
              onClearError={onClearError}
              send={(reason) => {
                move("settled");
                onDecline(reason || undefined);
              }}
              cancel={() => {
                move("decline");
                onMode("idle");
              }}
            />
          ) : (
            <StepUpConfirmationForm
              className={cardCss.confirmForm}
              password={
                card.needsPassword
                  ? { value: card.password, onChange: onPassword }
                  : undefined
              }
              canConfirm={() => {
                if (disabled || !model.canApprove) return false;
                if (!isTextRead(readKey)) {
                  showRest(readKey);
                  return false;
                }
                return true;
              }}
              onConfirm={() => {
                move("settled");
                onApprove();
              }}
            >
              {(model.canApprove || model.canDecline) && (
                <SheetActions>
                  {model.canApprove && (
                    <ReadFirstButton
                      textKey={readKey}
                      type="submit"
                      variant="primary"
                      size="page-action"
                      disabled={disabled}
                      focusableWhenDisabled
                      data-continue-action=""
                    >
                      {t("web.goalStepUp.approve")}
                    </ReadFirstButton>
                  )}
                  {card.needsPassword ? (
                    <Button
                      type="button"
                      variant="secondary"
                      size="page-action"
                      disabled={card.pending}
                      onClick={() => {
                        move("continue");
                        onMode("idle");
                      }}
                    >
                      {t("web.stepUp.back")}
                    </Button>
                  ) : (
                    model.canDecline && (
                      <Button
                        type="button"
                        variant="secondary"
                        size="page-action"
                        disabled={disabled}
                        data-decline-action=""
                        onClick={() => {
                          if (model.isReversal) {
                            move("settled");
                            onDecline();
                          } else {
                            onMode("declining");
                          }
                        }}
                      >
                        {t(
                          model.isReversal
                            ? "web.goalStepUp.dismiss"
                            : "web.goalStepUp.decline",
                        )}
                      </Button>
                    )
                  )}
                </SheetActions>
              )}
            </StepUpConfirmationForm>
          )}
        </div>
      )}
    </StepUpShell>
  );
}
