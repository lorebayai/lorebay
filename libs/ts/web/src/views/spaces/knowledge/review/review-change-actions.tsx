"use client";

import { useTranslations } from "#translator";
import { ActorMark } from "@lorebay/ui/actor-mark";
import { Button } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton } from "@lorebay/ui/read-first";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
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
  redoLine,
  type Decision,
  type Decisions,
  type ReviewChange,
  type ReviewContext,
  type ReviewDrafts,
  type ReviewEdits,
  type ReviewProposal,
} from "./review-model";
import { editFirstText, heldEditText } from "./review-text";
import { editedByText } from "../../../../shell/knowledge-credit";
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

const isolate = (value: string) => `\u2068${value}\u2069`;

export function TakeBack({
  phone,
  size,
  disabled,
  onTakeBack,
}: {
  phone: boolean;
  size: "touch" | "lg" | "md" | "sm";
  disabled?: boolean;
  onTakeBack: () => Promise<GoalDecisionResult>;
}) {
  const t = useTranslations();
  const [outcome, setOutcome] = useState<WriteOutcome>();
  return (
    <ConfirmDialog
      presentation={phone ? "sheet" : "dialog"}
      trigger={
        <Button size={size} disabled={disabled}>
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
  single,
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
  editHref,
  approveAll,
  onTakeBack,
  textKey,
  onShowRest,
  held,
}: {
  change: ReviewChange;
  decisions: Decisions;
  phone: boolean;
  single: boolean;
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
  editHref?: (change: ReviewChange) => string | undefined;
  approveAll: boolean;
  textKey?: string;
  onShowRest?: () => void;
  /** Takes back a change the reader wrote, before anyone decides it. */
  onTakeBack?: (changeId: string) => Promise<GoalDecisionResult>;
  /** The text shown is older than the change, so nothing is decided. */
  held?: boolean;
}) {
  const t = useTranslations();
  const { id, kind, stale, withdrawn } = change;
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
    if (decision.edited) {
      return (
        <p className={css.outcome} role="status">
          {editedByText(t, decision.recordedBy?.reviewer.name)}
        </p>
      );
    }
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
          stacked={phone}
          actionSize={actionSize}
          actionClassName={css.formAction}
          submitVariant={ownParty ? "secondary" : "primary"}
          draft={{
            value: draft.decline ?? emptyReason,
            focus: draft.focus && !readOnlyDecline,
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
      disabled={held}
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
      disabled={held}
      onClick={() => {
        onOpenForm("decline");
      }}
    >
      {t("web.knowledge.reviewActions.decline")}
    </Button>
  );

  if (stale) {
    if (change.staleReason === "removed")
      return (
        <p className={css.outcome}>
          {t("web.knowledge.reviewActions.entryRemoved")}
        </p>
      );
    // An out-of-date change of the reader's own by hand is taken back, not declined.
    const declinable = declines && mine !== "person";
    return (
      <div className={css.outcomes}>
        <p className={css.outcome}>
          {redoLine(t, mine, agent, declinable, Boolean(takeBack))}
        </p>
        {(takeBack || declinable) && (
          <ActionRow>
            {takeBack}
            {declinable && decline}
          </ActionRow>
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
  const showMarkViewed =
    approveAll && !phone && !ownParty && !single && !viewed;
  const editor =
    showApprove && !mustView && !held ? editHref?.(change) : undefined;
  const hasButtons =
    showApprove || canEdit || Boolean(takeBack) || declines || showMarkViewed;

  if (!showUnapprovable && !hasButtons) return null;

  return (
    <div className={css.outcomes}>
      {change.edited && <p role="status">{heldEditText(t)}</p>}
      {showUnapprovable && <UnapprovableRule />}
      {hasButtons && (
        <ActionRow>
          {showApprove && (
            <ReadFirstButton
              textKey={textKey}
              onShowRest={onShowRest}
              size={actionSize}
              variant={single || phone ? "primary" : "secondary"}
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
          {editor ? (
            <Button size={actionSize} render={<a href={editor} />}>
              {editFirstText(t)}
            </Button>
          ) : (
            canEdit && (
              <Button
                ref={editTrigger}
                size={actionSize}
                disabled={mustView || held}
                onClick={() => {
                  onOpenForm("edit");
                }}
              >
                {t("web.knowledge.reviewActions.edit")}
              </Button>
            )
          )}
          {takeBack}
          {declines && decline}
          {showMarkViewed && (
            <Button
              size={actionSize}
              variant="ghost"
              onClick={() => {
                onMarkViewed(id);
              }}
            >
              {t("web.knowledge.reviewActions.markViewed")}
            </Button>
          )}
        </ActionRow>
      )}
    </div>
  );
}
