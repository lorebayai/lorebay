"use client";

import { useTranslations } from "#translator";
import { ActorMark } from "@lorebay/ui/actor-mark";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useState, type Ref } from "react";
import { thrownWrite } from "../../../../shell/action-result";
import type { GoalDecisionResult } from "../../goals/confirm-achieved/confirm-achieved-view";
import {
  declineKnowledge,
  emptyReason,
  ReasonForm,
} from "../../requests/waiting-on-you/decision-reason";
import { editDraft, ReviewEdit, type EditDraft } from "./review-edit";
import {
  changeStatus,
  folderLabel,
  redoLine,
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

export function TakeBack({
  phone,
  size,
  disabled,
  onTakeBack,
}: {
  phone: boolean;
  size: "touch" | "lg" | "sm";
  disabled?: boolean;
  onTakeBack: () => Promise<GoalDecisionResult>;
}) {
  const [outcome, setOutcome] = useState<WriteOutcome>();
  return (
    <ConfirmDialog
      presentation={phone ? "sheet" : "dialog"}
      trigger={
        <Button size={size} disabled={disabled}>
          Take back
        </Button>
      }
      title="Take back this change?"
      confirmLabel="Take back"
      cancelLabel="Keep it"
      onOpenChange={() => {
        setOutcome(undefined);
      }}
      onConfirm={async () => {
        const refused = await onTakeBack().catch(thrownWrite);
        if (!refused) return;
        setOutcome(refused);
        // A rejected action keeps the dialog open over its outcome.
        throw new Error(refused.message);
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
  single,
  ownParty,
  mine,
  decidedElsewhere,
  form,
  draft,
  reviewer,
  agent,
  revised,
  folders,
  ruleDrafts,
  ruleIds,
  editTrigger,
  declineTrigger,
  isViewed,
  onOpenForm,
  onDraftChange,
  onCancelForm,
  onConfirm,
  onDecision,
  onMarkViewed,
  editOnApprove = true,
  approveAll,
  onTakeBack,
}: {
  change: ReviewChange;
  decisions: Decisions;
  phone: boolean;
  single: boolean;
  ownParty: boolean;
  mine?: ReviewProposal["mine"];
  decidedElsewhere: boolean;
  form: FormMode | null;
  draft: FormDraft;
  reviewer: ReviewContext["reviewer"];
  agent: string;
  revised: boolean;
  folders: ReviewContext["folders"];
  ruleDrafts: ReviewDrafts;
  ruleIds: ReadonlySet<string>;
  editTrigger: Ref<HTMLButtonElement>;
  declineTrigger: Ref<HTMLButtonElement>;
  isViewed: (id: string) => boolean;
  onOpenForm: (form: FormMode) => void;
  onDraftChange: (draft: FormDraft) => void;
  onCancelForm: () => void;
  onConfirm: (change: ReviewChange, edits?: ReviewEdits) => void;
  onDecision: (change: ReviewChange, decision: Decision) => void;
  onMarkViewed: (id: string) => void;
  editOnApprove?: boolean;
  approveAll: boolean;
  /** Takes back a change the reader wrote, before anyone decides it. */
  onTakeBack?: (changeId: string) => Promise<GoalDecisionResult>;
}) {
  const t = useTranslations();
  const { id, kind, stale, withdrawn } = change;
  const decision = decisions[id];
  const actionSize = phone ? "touch" : "lg";
  if (decidedElsewhere) return null;
  if (withdrawn) {
    return (
      <p className={css.outcome} role="status">
        <WithdrawnOutcome
          withdrawal={withdrawn}
          fallbackSubject="this change"
          prefix="Withdrawn · "
        />
      </p>
    );
  }
  if (decision) {
    const destination =
      decision.destinationPath &&
      folderLabel(folders, decision.destinationPath);
    return (
      <p className={css.outcome} role="status">
        <span>{changeStatus(decision, true)} by</span>
        <ActorMark actor={decision.recordedBy?.reviewer ?? reviewer} />
        {destination && <span>· Destination · {destination}</span>}
        {decision.name && <span>· {decision.name}</span>}
        {decision.reason && <span>· {decision.reason}</span>}
      </p>
    );
  }

  const rule = ruleIds.has(id);
  const viewed = isViewed(id);
  const mustView = revised && !viewed;
  const canEdit =
    editOnApprove &&
    !ownParty &&
    !change.unapprovable &&
    !(rule && change.stepUp) &&
    kind !== "remove" &&
    (kind !== "move" || folders.length > 0);

  if (form === "decline") {
    return (
      <div className={css.declineForm}>
        <ReasonForm
          key={id}
          form={{
            label: "Why decline?",
            variant: "optional",
            options: declineKnowledge(t),
            placeholder: "Write a reason",
            duplicatePlaceholder: "Entry name or key",
            hint: `Your reason goes back to ${agent}.`,
            submit: "Decline change",
          }}
          phone={phone}
          stacked={phone}
          actionSize={actionSize}
          actionClassName={css.formAction}
          submitVariant={ownParty ? "secondary" : "primary"}
          draft={{
            value: draft.decline ?? emptyReason,
            focus: draft.focus,
            onValueChange: (decline) => {
              onDraftChange({ ...draft, decline });
            },
          }}
          send={(reason, declineValue) => {
            onDecision(change, { kind: "declined", reason, declineValue });
          }}
          cancel={onCancelForm}
        />
      </div>
    );
  }

  const takeBack = change.mayTakeBack && onTakeBack && (
    <TakeBack
      phone={phone}
      size={actionSize}
      onTakeBack={() => onTakeBack(id)}
    />
  );
  const declines =
    !change.noDeclineDecision && !(mine === "person" && ownParty);
  const decline = (
    <Button
      ref={declineTrigger}
      variant={ownParty ? "ghost" : "secondary"}
      size={actionSize}
      onClick={() => {
        onOpenForm("decline");
      }}
    >
      Decline…
    </Button>
  );

  if (stale) {
    if (change.staleReason === "removed")
      return <p className={css.outcome}>Entry was removed</p>;
    // An out-of-date change of the reader's own by hand is taken back, not declined.
    const declinable = declines && mine !== "person";
    return (
      <div className={css.outcomes}>
        <p className={css.outcome}>
          {redoLine(mine, agent, declinable, Boolean(takeBack))}
        </p>
        {(takeBack || declinable) && (
          <div className={css.actions}>
            {takeBack}
            {declinable && decline}
          </div>
        )}
      </div>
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

  return (
    <div className={css.actions}>
      {!(ownParty && mine) && change.unapprovable && <UnapprovableRule />}
      {!ownParty && !change.unapprovable && !change.noApproveDecision && (
        <Button
          size={actionSize}
          variant={single || phone ? "primary" : "secondary"}
          disabled={mustView}
          onClick={() => {
            if (rule) onConfirm(change);
            else onDecision(change, { kind: "approved" });
          }}
        >
          {rule ? "Continue to approval" : "Approve"}
        </Button>
      )}
      {canEdit && (
        <Button
          ref={editTrigger}
          size={actionSize}
          disabled={mustView}
          onClick={() => {
            onOpenForm("edit");
          }}
        >
          Edit
        </Button>
      )}
      {takeBack}
      {declines && decline}
      {approveAll && !phone && !ownParty && !single && !viewed && (
        <Button
          size={actionSize}
          variant="ghost"
          onClick={() => {
            onMarkViewed(id);
          }}
        >
          Mark viewed
        </Button>
      )}
    </div>
  );
}
