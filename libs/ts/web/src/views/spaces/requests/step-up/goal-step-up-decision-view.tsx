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
import { useState } from "react";
import type {
  GoalEdits,
  StepUpEditReview,
} from "../../../../api/decision-review";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { ReasonForm } from "../waiting-on-you/decision-reason";
import { GoalProposal } from "../waiting-on-you/review-evidence";
import { channelWords } from "../goal-outcome";
import { initials } from "../../../people/members/model";
import {
  buildGoalEdits,
  createGoalEditDraft,
  goalEditsSignature,
  GoalStepUpEditForm,
  reconcileGoalEditDraft,
  validateGoalEditDraft,
  type GoalEditDraft,
  type GoalEditOpenSections,
} from "./goal-step-up-edit-form";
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

export type GoalStepUpReviewResult =
  | { kind: "ok"; review: StepUpEditReview }
  | { kind: "invalid"; detail: string }
  | { kind: "handled" };

export type GoalStepUpInitialEditing = {
  draft?: GoalEditDraft;
  review?: StepUpEditReview;
  error?: string;
  openSections?: GoalEditOpenSections;
};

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
  editsDiscarded,
  decisionStatus,
  navigation,
  card,
  initialEditing,
  onApprove,
  onEditApprove,
  onReviewEdits,
  onAbandonCarriedEdit,
  onEnterEditMode,
  onExitEditMode,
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
  editsDiscarded?: boolean;
  decisionStatus?: WriteOutcome;
  navigation: RouteNavigation;
  card: RuleStepUpCardState;
  initialEditing?: GoalStepUpInitialEditing;
  onApprove: () => void;
  onEditApprove?: (
    edit: GoalEdits | undefined,
    review: StepUpEditReview,
  ) => void;
  onReviewEdits?: (edit: GoalEdits) => Promise<GoalStepUpReviewResult>;
  onAbandonCarriedEdit?: () => void;
  onEnterEditMode?: () => void;
  onExitEditMode?: () => void;
  onDecline: (reason?: string) => void;
  onMode: (mode: RuleStepUpCardState["mode"]) => void;
  onPassword: (value: string) => void;
  onClearError: () => void;
  onRetryOnline?: () => void;
  onReload?: () => void;
}) {
  const editResetKey = `${model.requestId}:${String(model.proposalVersion)}:${model.status}:${model.canApprove ? "1" : "0"}:${model.readOnly ? "ro" : "rw"}:${model.hasCarriedEdit ? (model.editHash ?? "") : ""}`;
  return (
    <GoalStepUpDecisionInner
      key={editResetKey}
      model={model}
      phone={phone}
      online={online}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      editsDiscarded={editsDiscarded}
      decisionStatus={decisionStatus}
      navigation={navigation}
      card={card}
      initialEditing={initialEditing}
      onApprove={onApprove}
      onEditApprove={onEditApprove}
      onReviewEdits={onReviewEdits}
      onAbandonCarriedEdit={onAbandonCarriedEdit}
      onEnterEditMode={onEnterEditMode}
      onExitEditMode={onExitEditMode}
      onDecline={onDecline}
      onMode={onMode}
      onPassword={onPassword}
      onClearError={onClearError}
      onRetryOnline={onRetryOnline}
      onReload={onReload}
    />
  );
}

function GoalStepUpDecisionInner({
  model,
  phone,
  online,
  refreshFailed,
  signInNotice,
  editsDiscarded,
  decisionStatus,
  navigation,
  card,
  initialEditing,
  onApprove,
  onEditApprove,
  onReviewEdits,
  onAbandonCarriedEdit,
  onEnterEditMode,
  onExitEditMode,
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
  editsDiscarded?: boolean;
  decisionStatus?: WriteOutcome;
  navigation: RouteNavigation;
  card: RuleStepUpCardState;
  initialEditing?: GoalStepUpInitialEditing;
  onApprove: () => void;
  onEditApprove?: (
    edit: GoalEdits | undefined,
    review: StepUpEditReview,
  ) => void;
  onReviewEdits?: (edit: GoalEdits) => Promise<GoalStepUpReviewResult>;
  onAbandonCarriedEdit?: () => void;
  onEnterEditMode?: () => void;
  onExitEditMode?: () => void;
  onDecline: (reason?: string) => void;
  onMode: (mode: RuleStepUpCardState["mode"]) => void;
  onPassword: (value: string) => void;
  onClearError: () => void;
  onRetryOnline?: () => void;
  onReload?: () => void;
}) {
  const t = useTranslations();
  const pending = model.status === "pending";
  const canEdit =
    pending &&
    !model.readOnly &&
    model.canApprove &&
    !model.isDrop &&
    !model.isReversal &&
    Boolean(model.editSource) &&
    Boolean(onReviewEdits);
  const diffBase = model.baseEditSource ?? model.editSource;
  const seedSource = model.editSource;

  const [editing, setEditing] = useState(
    Boolean(initialEditing && canEdit && seedSource),
  );
  const [draft, setDraft] = useState<GoalEditDraft | undefined>(() =>
    initialEditing?.draft
      ? initialEditing.draft
      : initialEditing && seedSource
        ? model.baseEditSource
          ? reconcileGoalEditDraft(model.baseEditSource, seedSource)
          : createGoalEditDraft(seedSource)
        : undefined,
  );
  const [reviewed, setReviewed] = useState<{
    signature: string;
    review: StepUpEditReview;
  }>();
  const [reviewState, setReviewState] = useState<{
    reviewing: boolean;
    error?: string;
  }>({ reviewing: false, error: initialEditing?.error });

  const initialReviewed =
    initialEditing?.review && draft && diffBase && !reviewed
      ? {
          signature: goalEditsSignature(buildGoalEdits(diffBase, draft)),
          review: initialEditing.review,
        }
      : undefined;
  const activeReviewed = reviewed ?? initialReviewed;

  const draftError = draft ? validateGoalEditDraft(draft) : null;
  const currentEdits = draft && diffBase ? buildGoalEdits(diffBase, draft) : {};
  const currentSignature = goalEditsSignature(currentEdits);
  const reviewedEdit =
    editing &&
    !draftError &&
    activeReviewed &&
    activeReviewed.signature === currentSignature
      ? activeReviewed.review
      : undefined;

  const { bindCard, pendingFocusRef } = useStepUpCardFocus(
    [{ id: model.requestId, kind: pending ? "open" : "decided" }],
    { [model.requestId]: card },
  );
  const disabled = !online || card.pending || reviewState.reviewing;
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

  const activeEditHash = editing
    ? (reviewedEdit?.edit_hash ?? "")
    : (model.editHash ?? "");
  const readKey = `${model.requestId}:${String(model.proposalVersion)}:${activeEditHash}`;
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
  const editedReceiptDetail =
    resolution &&
    resolution.decision === "approve_goal" &&
    resolution.edited === true &&
    resolution.by?.name
      ? t.rich("web.goalStepUp.editedBeforeApproving", {
          owner: resolution.by.name,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        })
      : undefined;
  const baseRequiresStepUp = model.baseRequiresStepUp ?? model.requiresStepUp;
  const needsPasswordForEdit = Boolean(
    card.needsPassword && reviewedEdit?.requires_step_up,
  );
  const reviewedProposal =
    reviewedEdit && editing
      ? model.kind === "goal-proposal" && reviewedEdit.terms
        ? ({
            kind: "goal-terms",
            owner:
              model.review?.kind === "goal-terms"
                ? model.review.owner
                : { id: "", name: "" },
            terms: reviewedEdit.terms,
          } as const)
        : goalReview && "difference" in goalReview.change
          ? ({
              kind: "goal",
              change: {
                ...goalReview.change,
                fields: undefined,
                difference: reviewedEdit.difference,
                effects: reviewedEdit.effects,
                preview: reviewedEdit.preview
                  ? {
                      health: reviewedEdit.preview.health,
                      reason: reviewedEdit.preview.reason,
                      checks:
                        reviewedEdit.terms?.checks.map(
                          ({ id, key, state }) => ({
                            id,
                            key,
                            state,
                          }),
                        ) ?? [],
                    }
                  : null,
                freshSignIn: reviewedEdit.requires_step_up,
              },
            } as const)
          : undefined
      : undefined;

  async function runReview() {
    if (!onReviewEdits || !draft || !diffBase || reviewState.reviewing) return;
    const validationError = validateGoalEditDraft(draft);
    if (validationError) {
      setReviewed(undefined);
      const message =
        validationError === "budgetAmount"
          ? t("web.goalStepUp.invalidBudgetAmount")
          : validationError === "targetBaseline"
            ? t("web.goalStepUp.invalidTargetBaseline")
            : t("web.goalStepUp.invalidTargetValue");
      setReviewState({ reviewing: false, error: message });
      return;
    }
    setReviewState({ reviewing: true, error: undefined });
    const edits = buildGoalEdits(diffBase, draft);
    const sig = goalEditsSignature(edits);
    const outcome = await onReviewEdits(edits);
    if (outcome.kind === "ok") {
      setReviewed({ signature: sig, review: outcome.review });
      setReviewState({ reviewing: false, error: undefined });
      if (card.needsPassword || card.refusal) onMode("idle");
    } else if (outcome.kind === "invalid") {
      setReviewed(undefined);
      setReviewState({ reviewing: false, error: outcome.detail });
      if (card.needsPassword || card.refusal) onMode("idle");
    } else {
      setReviewState({ reviewing: false, error: undefined });
    }
  }

  function enterEdit() {
    if (!seedSource) return;
    setDraft(
      model.baseEditSource
        ? reconcileGoalEditDraft(model.baseEditSource, seedSource)
        : createGoalEditDraft(seedSource),
    );
    setReviewed(undefined);
    setReviewState({ reviewing: false, error: undefined });
    setEditing(true);
    onEnterEditMode?.();
  }

  function exitEdit() {
    setEditing(false);
    setDraft(undefined);
    setReviewed(undefined);
    setReviewState({ reviewing: false, error: undefined });
    onExitEditMode?.();
  }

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
          {pending && editsDiscarded && !model.hasCarriedEdit && (
            <Notice tone="info" role="status">
              {t("web.goalStepUp.editsDiscarded")}
            </Notice>
          )}
          {pending && model.hasCarriedEdit && !model.readOnly && !editing && (
            <Notice
              tone="info"
              action={
                onAbandonCarriedEdit
                  ? {
                      label: t("web.goalStepUp.abandonEdits"),
                      onClick: onAbandonCarriedEdit,
                    }
                  : undefined
              }
            >
              {t("web.requestStepUp.dialog.heldEditNotice")}
            </Notice>
          )}
          {canEdit && editing && draft && diffBase ? (
            <>
              <GoalStepUpEditForm
                source={diffBase}
                draft={draft}
                members={model.members ?? []}
                phone={phone}
                disabled={disabled}
                error={reviewState.error}
                initialOpen={initialEditing?.openSections}
                onChange={(next) => {
                  setDraft(next);
                  setReviewState((current) =>
                    current.error ? { ...current, error: undefined } : current,
                  );
                  if (card.needsPassword || card.refusal) onMode("idle");
                }}
              />
              {reviewedEdit && (
                <>
                  {reviewedEdit.edit_hash === null ? (
                    <Notice tone="info">
                      {t("web.goalStepUp.editNoChanges")}
                    </Notice>
                  ) : model.kind === "goal-change" &&
                    reviewedEdit.requires_step_up &&
                    !baseRequiresStepUp ? (
                    <Notice tone="warning">
                      {t("web.goalStepUp.editRequiresStepUpNotice")}
                    </Notice>
                  ) : model.kind === "goal-change" &&
                    !reviewedEdit.requires_step_up &&
                    baseRequiresStepUp ? (
                    <Notice tone="info">
                      {t("web.goalStepUp.editClearsStepUpNotice")}
                    </Notice>
                  ) : null}
                  {model.kind === "goal-proposal" &&
                    reviewedEdit.title &&
                    reviewedEdit.title !== model.target.title && (
                      <p className={cardCss.batchFollows}>
                        {t("web.goalStepUp.reviewedTitle", {
                          title: reviewedEdit.title,
                        })}
                      </p>
                    )}
                  {reviewedProposal && (
                    <GoalProposal
                      review={reviewedProposal}
                      headingLevel={2}
                      proposalVersion={
                        reviewedProposal.kind === "goal-terms"
                          ? model.proposalVersion
                          : undefined
                      }
                      sheet={
                        reviewedProposal.kind === "goal"
                          ? {
                              why: claim,
                              claim: reviewedProposal.change.rationale,
                            }
                          : undefined
                      }
                    />
                  )}
                  <TextEnd textKey={readKey} />
                </>
              )}
            </>
          ) : (
            <>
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
            </>
          )}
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
                  detail: editedReceiptDetail ?? declineDetail,
                }}
              />
            ) : model.status === "withdrawn" ? null : (
              <Notice tone="stale" title={t("web.stepUp.decidedStale")}>
                {model.reason || undefined}
              </Notice>
            )
          ) : model.readOnly || refreshFailed ? null : canEdit && editing ? (
            <StepUpConfirmationForm
              className={cardCss.confirmForm}
              password={
                needsPasswordForEdit
                  ? { value: card.password, onChange: onPassword }
                  : undefined
              }
              canConfirm={() => {
                if (disabled || !model.canApprove) return false;
                if (!reviewedEdit) {
                  void runReview();
                  return false;
                }
                if (!isTextRead(readKey)) {
                  showRest(readKey);
                  return false;
                }
                return true;
              }}
              onConfirm={() => {
                if (!reviewedEdit) return;
                move("settled");
                const editToSend =
                  reviewedEdit.edit_hash !== null ? currentEdits : undefined;
                if (onEditApprove) {
                  onEditApprove(editToSend, reviewedEdit);
                } else {
                  onApprove();
                }
              }}
            >
              <SheetActions>
                {reviewedEdit ? (
                  <ReadFirstButton
                    textKey={readKey}
                    type="submit"
                    variant="primary"
                    size="page-action"
                    disabled={disabled}
                    focusableWhenDisabled
                    data-continue-action=""
                  >
                    {t(
                      reviewedEdit.edit_hash !== null
                        ? "web.goalStepUp.approveWithEdits"
                        : "web.goalStepUp.approve",
                    )}
                  </ReadFirstButton>
                ) : (
                  <Button
                    type="submit"
                    variant="primary"
                    size="page-action"
                    disabled={disabled}
                    focusableWhenDisabled
                  >
                    {t(
                      reviewState.reviewing
                        ? "web.goalStepUp.reviewingEdits"
                        : "web.goalStepUp.reviewEdits",
                    )}
                  </Button>
                )}
                <Button
                  type="button"
                  variant="secondary"
                  size="page-action"
                  disabled={card.pending || reviewState.reviewing}
                  onClick={exitEdit}
                >
                  {t("web.goalStepUp.cancelEdits")}
                </Button>
              </SheetActions>
            </StepUpConfirmationForm>
          ) : card.mode === "declining" && !model.isReversal ? (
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
                <>
                  <SheetActions>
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
                  </SheetActions>
                  {canEdit && !card.needsPassword && (
                    <div className={cardCss.editLinkRow}>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        disabled={disabled}
                        onClick={enterEdit}
                      >
                        {t("web.goalStepUp.editThenApprove")}
                      </Button>
                    </div>
                  )}
                </>
              )}
            </StepUpConfirmationForm>
          )}
        </div>
      )}
    </StepUpShell>
  );
}
