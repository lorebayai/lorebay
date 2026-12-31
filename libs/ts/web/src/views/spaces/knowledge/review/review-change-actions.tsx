"use client";

import { useTranslations } from "#translator";
import { ActorMark } from "@lorebay/ui/actor-mark";
import { Button } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton } from "@lorebay/ui/read-first";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useState, type Ref } from "react";
import { refusalText, thrownWrite } from "../../../../shell/action-result";
import type { GoalDecisionResult } from "../../goals/confirm-achieved/confirm-achieved-view";
import { ActionRow } from "../../requests/waiting-on-you/action-row";
import {
  declineKnowledge,
  emptyReason,
  ReasonForm,
} from "../../requests/waiting-on-you/decision-reason";
import { usePressHold } from "../../requests/use-press-hold";
import { editDraft, ReviewEdit, type EditDraft } from "./review-edit";
import {
  decisionStatusCode,
  folderLabel,
  type Decision,
  type Decisions,
  type ReviewChange,
  type ReviewContext,
  type ReviewDrafts,
  type ReviewEdits,
  type ReviewProposal,
} from "./review-model";
import css from "./focused-review.module.css";
import { WithdrawnOutcome } from "./review-withdrawn";

export type FormMode = "edit" | "decline";

export function canEditChange(
  change: ReviewChange,
  {
    editOnApprove,
    ownParty,
    rule,
    folders,
  }: {
    editOnApprove: boolean;
    ownParty: boolean;
    rule: boolean;
    folders: ReviewContext["folders"];
  },
) {
  return (
    editOnApprove &&
    !ownParty &&
    !change.unapprovable &&
    !(rule && change.stepUp) &&
    change.kind !== "remove" &&
    (change.kind !== "move" || folders.length > 0)
  );
}

export interface FormDraft {
  edit?: EditDraft;
  decline?: ReasonFieldValue;
  /** Set when the reader opens the form and cleared when Comments moves it, so only opening takes focus. */
  focus: boolean;
}

export function UnapprovableRule() {
  const t = useTranslations();
  return (
    <CapabilityLine cause="unsupported">
      {t("web.knowledge.ruleUnapprovable")}
    </CapabilityLine>
  );
}

export type TakeBackChange = (
  proposal: ReviewProposal,
  changeId: string,
) => Promise<GoalDecisionResult>;

const isolate = (value: string) => `\u2068${value}\u2069`;

export function TakeBack({
  phone,
  size,
  quiet,
  disabled,
  onTakeBack,
}: {
  phone: boolean;
  size: "touch" | "lg" | "md" | "sm";
  quiet?: boolean;
  disabled?: boolean;
  onTakeBack: () => Promise<GoalDecisionResult>;
}) {
  const t = useTranslations();
  const [outcome, setOutcome] = useState<WriteOutcome>();
  return (
    <ConfirmDialog
      presentation={phone ? "sheet" : "dialog"}
      trigger={
        <Button
          size={size}
          variant={quiet ? "ghost" : undefined}
          disabled={disabled}
        >
          {t("web.knowledge.reviewActions.takeBack")}
        </Button>
      }
      title={t("web.knowledge.reviewActions.takeBackTitle")}
      confirmLabel={t("web.knowledge.reviewActions.takeBack")}
      cancelLabel={t("web.knowledge.reviewActions.keepIt")}
      onOpenChange={() => {
        setOutcome(undefined);
      }}
      onConfirm={async () => {
        const raw = await onTakeBack().catch(thrownWrite);
        if (!raw) return;
        const refused =
          "messageKey" in raw
            ? {
                kind: raw.kind,
                message: refusalText(t, raw) ?? raw.message,
              }
            : raw;
        setOutcome(refused);
        // A rejected action keeps the dialog open over its outcome.
        throw new Error("message" in refused ? refused.message : undefined);
      }}
    >
      <OutcomeLine outcome={outcome} />
    </ConfirmDialog>
  );
}

export function ReviewChangeActions({
  change,
  decisions,
  phone,
  ownParty,
  mine,
  decidedElsewhere,
  form,
  readOnlyDecline,
  draft,
  reviewer,
  agent,
  revised,
  folders,
  ruleDrafts,
  ruleIds,
  declineTrigger,
  declineOutcome,
  isViewed,
  onOpenForm,
  onDraftChange,
  onCancelForm,
  onConfirm,
  onDecision,
  editOnApprove = true,
  onTakeBack,
  textKey,
  onShowRest,
  held,
}: {
  change: ReviewChange;
  decisions: Decisions;
  phone: boolean;
  ownParty: boolean;
  mine?: ReviewProposal["mine"];
  decidedElsewhere: boolean;
  form: FormMode | null;
  readOnlyDecline?: boolean;
  draft: FormDraft;
  reviewer: ReviewContext["reviewer"];
  agent: string;
  revised: boolean;
  folders: ReviewContext["folders"];
  ruleDrafts: ReviewDrafts;
  ruleIds: ReadonlySet<string>;
  declineTrigger: Ref<HTMLButtonElement>;
  isViewed: (id: string) => boolean;
  onOpenForm: (form: FormMode) => void;
  onDraftChange: (draft: FormDraft) => void;
  declineOutcome?: WriteOutcome;
  onCancelForm: () => void;
  onConfirm: (change: ReviewChange, edits?: ReviewEdits) => void;
  onDecision: (change: ReviewChange, decision: Decision) => void;
  editOnApprove?: boolean;
  textKey?: string;
  onShowRest?: () => void;
  /** Takes back a change the reader wrote, before anyone decides it. */
  onTakeBack?: (changeId: string) => Promise<GoalDecisionResult>;
  /** The text shown is older than the change, so nothing is decided. */
  held?: boolean;
}) {
  const [declineSent, setDeclineSent] = useState(false);
  const t = useTranslations();
  const { id, stale, withdrawn } = change;
  const decision = decisions[id];
  const actionSize = phone ? "touch" : "lg";
  const tooSoon = usePressHold(id);
  if (decidedElsewhere && !readOnlyDecline) return null;
  if (withdrawn && !readOnlyDecline) {
    return (
      <p className={css.outcome} role="status">
        <WithdrawnOutcome withdrawal={withdrawn} itemKind="change" showPrefix />
      </p>
    );
  }
  if (decision && !readOnlyDecline) {
    const destination =
      decision.destinationPath &&
      folderLabel(folders, decision.destinationPath);
    return (
      <p className={css.outcome} role="status">
        {destination ? (
          t.rich("web.knowledge.reviewActions.statusByWithDestination", {
            status: decisionStatusCode(decision),
            folder: isolate(destination),
            statusLine: (chunks) => <span>{chunks}</span>,
            destinationLine: (chunks) => <span>{chunks}</span>,
            actor: () => (
              <ActorMark actor={decision.recordedBy?.reviewer ?? reviewer} />
            ),
          })
        ) : (
          <span>
            {t.rich("web.knowledge.reviewActions.statusBy", {
              status: decisionStatusCode(decision),
              actor: () => (
                <ActorMark actor={decision.recordedBy?.reviewer ?? reviewer} />
              ),
            })}
          </span>
        )}
        {decision.name && (
          <span>
            {"· "}
            <bdi>{decision.name}</bdi>
          </span>
        )}
        {decision.reason && (
          <span>
            {"· "}
            <bdi>{decision.reason}</bdi>
          </span>
        )}
      </p>
    );
  }

  if (change.erasure) return null;

  const rule = ruleIds.has(id);
  const viewed = isViewed(id);
  const mustView = revised && !viewed;
  const canEdit = canEditChange(change, {
    editOnApprove,
    ownParty,
    rule,
    folders,
  });

  const declineDialog = form === "decline" && (
    <Dialog
      open
      presentation={phone ? "sheet" : "dialog"}
      onOpenChange={(open) => {
        if (!open) onCancelForm();
      }}
    >
      <DialogBackdrop />
      <DialogContent className={css.declineDialog}>
        <DialogHeader>
          <DialogTitle>
            {t("web.knowledgeReview.change.declineTitle")}
          </DialogTitle>
        </DialogHeader>
        <DialogBody>
          <ReasonForm
            key={id}
            dialog
            readOnly={readOnlyDecline || held}
            form={{
              label: t("web.knowledge.reviewActions.whyDecline"),
              variant: "optional",
              options: declineKnowledge(t),
              placeholder: t("web.knowledge.reviewActions.writeReason"),
              duplicatePlaceholder: t(
                "web.knowledge.reviewActions.duplicatePlaceholder",
              ),
              hint: t("web.knowledge.reviewActions.declineHint", {
                agent: isolate(agent),
              }),
              submit: t("web.knowledge.reviewActions.declineSubmit"),
            }}
            phone={phone}
            submitVariant={ownParty ? "secondary" : "primary"}
            draft={{
              value: draft.decline ?? emptyReason,
              focus: draft.focus && !readOnlyDecline,
              onValueChange: (decline) => {
                onDraftChange({ ...draft, decline });
              },
            }}
            outcome={declineSent ? declineOutcome : undefined}
            send={(reason, declineValue) => {
              setDeclineSent(true);
              onDecision(change, { kind: "declined", reason, declineValue });
            }}
            cancel={onCancelForm}
          />
        </DialogBody>
      </DialogContent>
    </Dialog>
  );

  // On a phone a held edit's group ends with the quiet Take back, after Decline.
  const takeBackLast = phone && change.edited;
  const takeBack = change.mayTakeBack && onTakeBack && (
    <TakeBack
      phone={phone}
      size={actionSize}
      quiet={takeBackLast}
      disabled={held}
      onTakeBack={() => onTakeBack(id)}
    />
  );
  const declines =
    !change.noDeclineDecision && !(mine === "person" && ownParty);
  const decline = (
    <Button
      ref={declineTrigger}
      variant="secondary"
      size={actionSize}
      disabled={held}
      onClick={() => {
        setDeclineSent(false);
        onOpenForm("decline");
      }}
    >
      {t("web.knowledge.reviewActions.decline")}
    </Button>
  );

  if (stale) {
    if (change.staleReason === "removed") return declineDialog || null;
    // An out-of-date change of the reader's own by hand is taken back, not declined.
    const declinable = declines && mine !== "person";
    return (
      <>
        {(takeBack || declinable) && (
          <ActionRow>
            {takeBack}
            {declinable && decline}
          </ActionRow>
        )}
        {declineDialog}
      </>
    );
  }

  if (form === "edit" && canEdit && !mustView) {
    return (
      <ReviewEdit
        key={id}
        change={change}
        value={draft.edit ?? editDraft(change, ruleDrafts[id])}
        folders={folders}
        phone={phone}
        rule={rule}
        disabled={held}
        focusOnOpen={draft.focus}
        onValueChange={(edit) => {
          onDraftChange({ ...draft, edit });
        }}
        onCancel={onCancelForm}
        onSubmit={(edits) => {
          if (rule) onConfirm(change, edits);
          else onDecision(change, { kind: "approved", ...edits });
        }}
      />
    );
  }

  const showUnapprovable = !(ownParty && mine) && change.unapprovable;
  const showApprove =
    !ownParty && !change.unapprovable && !change.noApproveDecision;
  const hasButtons = showApprove || Boolean(takeBack) || declines;

  if (!showUnapprovable && !hasButtons) return declineDialog || null;

  return (
    <div className={css.outcomes}>
      {showUnapprovable && <UnapprovableRule />}
      {hasButtons && (
        <ActionRow>
          {showApprove && (
            <ReadFirstButton
              textKey={textKey}
              onShowRest={onShowRest}
              size={actionSize}
              variant="primary"
              data-dialog-submit=""
              disabled={mustView || held}
              onClick={(event) => {
                if (!isTextRead(textKey) || tooSoon(event.detail > 0)) return;
                if (rule) onConfirm(change);
                else onDecision(change, { kind: "approved" });
              }}
            >
              {rule
                ? t("web.knowledge.reviewActions.continueToApproval")
                : t("web.knowledge.reviewActions.approve")}
            </ReadFirstButton>
          )}
          {!takeBackLast && takeBack}
          {declines && decline}
          {takeBackLast && takeBack}
        </ActionRow>
      )}
      {declineDialog}
    </div>
  );
}
