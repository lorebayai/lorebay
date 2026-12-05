import { Button } from "@lorebay/ui/button";
import { StepUpView } from "../../requests/step-up/step-up-view";
import { routeIsVisible } from "../../../../shell/route-navigation";
import { Field, FieldLabel } from "@lorebay/ui/field";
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
  const { amount, payee, period, goal, goalHref, gate } = approval;
  return (
    <div
      className={approvalCss.evidence}
      data-confirmation={confirmation || undefined}
    >
      <div className={approvalCss.terms}>
        <strong>{amount}</strong>
        <span>
          {payee} · {period}
        </span>
      </div>
      <p className={approvalCss.policy}>
        <Link href={goalHref}>{goal}</Link> · Ask before:{" "}
        {gate ? <q>{gate}</q> : "not listed"}
      </p>
    </div>
  );
}

export function ApprovalStepUp({ view }: { view: TaskView }) {
  const { approvalStepUp: stepUp, decisionAsk: ask } = view;
  if (
    !view.stepUp ||
    !stepUp ||
    !ask ||
    stepUp.requestId !== ask.id ||
    stepUp.targetId !== view.taskId ||
    stepUp.spaceId !== view.spaceId ||
    stepUp.namespace !== view.namespace
  )
    return null;
  return (
    <StepUpView
      {...stepUp}
      navigation={view.navigation}
      webBase={view.webBase}
      onBack={() => {
        view.setStepUp(false);
      }}
    />
  );
}

export function ApprovalControls({ view, ask }: { view: TaskView; ask: Ask }) {
  const [declining, setDeclining] = useState(false);
  const [reason, setReason] = useState("");
  const approval = ask.approval;
  if (!approval) return null;
  const { amount, payee, gate } = approval;
  const eligible =
    !gate ||
    (!!view.approvalStepUp &&
      view.approvalStepUp.requestId === ask.id &&
      routeIsVisible(view.navigation, "step_up_link"));
  const { answerRecord } = view;

  function finish(words: string) {
    view.answer(ask, { text: words });
    setDeclining(false);
  }

  return (
    <>
      <ApprovalEvidence approval={approval} />
      {answerRecord ? (
        <p className={css.line} role="status">
          {answerRecord.words} · {view.scene.viewer} · {answerRecord.date} ·{" "}
          {answerRecord.channel}
        </p>
      ) : declining ? (
        <form
          className={approvalCss.form}
          onSubmit={(event) => {
            event.preventDefault();
            finish(reason.trim() ? `Declined · ${reason.trim()}` : "Declined");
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
            <Button variant="primary" size={view.buttonSize} type="submit">
              Decline payment
            </Button>
            <Button
              variant="ghost"
              size={view.buttonSize}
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
            aria-haspopup={gate ? "dialog" : undefined}
            onClick={() => {
              if (!eligible) return;
              if (gate) view.setStepUp(true);
              else finish(`Approved ${amount} to ${payee}`);
            }}
          >
            Approve
          </Button>
          <Button
            size={view.buttonSize}
            onClick={() => {
              setDeclining(true);
            }}
          >
            Decline…
          </Button>
        </div>
      )}
    </>
  );
}
