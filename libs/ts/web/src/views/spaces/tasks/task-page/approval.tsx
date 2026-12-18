import { Button } from "@lorebay/ui/button";
import { StepUpView } from "../../requests/step-up/step-up-view";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { TaskLink as Link } from "./frame";
import { Textarea } from "@lorebay/ui/textarea";
import { useState } from "react";
import type { Ask } from "./model";
import type { TaskView } from "./use-task";
import css from "./decision.module.css";
import approvalCss from "./approval.module.css";

function ApprovalEvidence({
  approval,
  confirmation = false,
}: {
  approval: NonNullable<Ask["approval"]>;
  confirmation?: boolean;
}) {
  const { values, preview, amount, payee, period, goal, goalHref, gate } =
    approval;
  const subline = [payee, period].filter(Boolean).join(" · ");
  return (
    <div
      className={approvalCss.evidence}
      data-confirmation={confirmation || undefined}
    >
      {values && values.length > 0 ? (
        <dl className={approvalCss.values}>
          {values.map(({ name, value }, index) => (
            <div key={`${name}:${String(index)}`}>
              <dt>{name}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      ) : (
        (amount || subline) && (
          <div className={approvalCss.terms}>
            {amount && <strong>{amount}</strong>}
            {subline && <span>{subline}</span>}
          </div>
        )
      )}
      {!!preview?.length && (
        <ul className={approvalCss.preview}>
          {preview.map((line, index) => (
            <li key={index}>{line}</li>
          ))}
        </ul>
      )}
      {(goal || gate) && (
        <p className={approvalCss.policy}>
          {goal && (
            <>
              <Link href={goalHref}>{goal}</Link> ·{" "}
            </>
          )}
          Ask before: {gate ? <q>{gate}</q> : "not listed"}
        </p>
      )}
    </div>
  );
}

export function ApprovalStepUp({ view }: { view: TaskView }) {
  const { approvalStepUp: stepUp } = view;
  if (!view.stepUp || !stepUp) return null;
  return (
    <StepUpView
      {...stepUp}
      onDecide={(intent) => {
        view.decideFocusedPayment(intent);
      }}
      navigation={view.navigation}
      webBase={view.webBase}
      onBackToTask={() => {
        view.setStepUp(false);
      }}
    />
  );
}

export function ApprovalControls({ view, ask }: { view: TaskView; ask: Ask }) {
  return (
    <ScopedApproval key={view.approvalKey || ask.id} view={view} ask={ask} />
  );
}

function ScopedApproval({ view, ask }: { view: TaskView; ask: Ask }) {
  const [declining, setDeclining] = useState(false);
  const [reason, setReason] = useState("");
  const approval = ask.approval;
  if (!approval) return null;
  const declineAction =
    approval.amount && !approval.values?.length
      ? "Decline payment"
      : "Decline approval";
  const eligible = view.canApprovePayment || view.canAcceptFocusedPayment;
  const { answerRecord } = view;

  return (
    <>
      <ApprovalEvidence approval={approval} />
      <OutcomeLine
        outcome={
          view.requestError
            ? { kind: "refused", message: view.requestError }
            : undefined
        }
      />
      {answerRecord ? (
        <p className={css.line} role="status">
          {answerRecord.words} · {view.scene.viewer} · {answerRecord.date} ·{" "}
          {answerRecord.channel}
        </p>
      ) : declining && (view.canDeclinePayment || view.approvalPending) ? (
        <form
          className={approvalCss.form}
          onSubmit={(event) => {
            event.preventDefault();
            view.decidePayment("decline_request", reason);
          }}
          onKeyDown={(event) => {
            if (event.defaultPrevented || event.nativeEvent.isComposing) return;
            if (
              event.key === "Enter" &&
              !event.shiftKey &&
              !event.altKey &&
              !event.ctrlKey &&
              !event.metaKey &&
              event.target instanceof HTMLTextAreaElement
            ) {
              event.preventDefault();
              event.currentTarget.requestSubmit();
              return;
            }
            if (event.key === "Escape") {
              event.preventDefault();
              event.stopPropagation();
              setDeclining(false);
            }
          }}
        >
          <Field>
            <FieldLabel>Why decline?</FieldLabel>
            <Textarea
              autoFocus
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          </Field>
          <div className={css.stack} data-phone={view.phone || undefined}>
            <Button
              variant="primary"
              size={view.buttonSize}
              type="submit"
              disabled={!view.canDeclinePayment}
            >
              {declineAction}
            </Button>
            <Button
              variant="ghost"
              size={view.buttonSize}
              disabled={!view.canDeclinePayment}
              onClick={() => {
                setDeclining(false);
              }}
            >
              Back
            </Button>
          </div>
        </form>
      ) : (
        <div className={css.stack} data-phone={view.phone || undefined}>
          <Button
            variant="primary"
            size={view.buttonSize}
            data-approval-approve=""
            disabled={!eligible}
            onClick={() => {
              if (!eligible) return;
              if (view.canApprovePayment) view.decidePayment("approve_request");
              else view.setStepUp(true);
            }}
          >
            Approve
          </Button>
          {view.canDeclinePayment && (
            <Button
              size={view.buttonSize}
              onClick={() => {
                setDeclining(true);
              }}
            >
              Decline…
            </Button>
          )}
        </div>
      )}
    </>
  );
}
