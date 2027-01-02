"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { AnswerOptions } from "@lorebay/ui/answer-options";
import { Button } from "@lorebay/ui/button";
import {
  isTextRead,
  ReadFirstButton,
  readFirstKey,
  TextEnd,
} from "@lorebay/ui/read-first";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { IconButton } from "@lorebay/ui/icon-button";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { RequestRowHeld } from "@lorebay/ui/request-row";
import { Textarea } from "@lorebay/ui/textarea";
import { UnsentWords } from "@lorebay/ui/unsent-words";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useContext, useEffect, useRef, useState } from "react";
import { FrameSingleKeys } from "../../../../shell/app-frame";
import {
  followRouteLink,
  viewStateKey,
} from "../../../../shell/route-navigation";
import { useTaskActor } from "./frame";
import type { Ask, RequestPager } from "./model";
import css from "./task-request-controls.module.css";
import { isAskForReader } from "./model";
import { usePressHold } from "../../requests/use-press-hold";
import { ApprovalBlock } from "../../requests/approval-block";
import type { TaskView } from "./use-task";

export function TaskRequestPager({
  position,
  total,
  onPrevious,
  onNext,
  phone,
}: RequestPager & { phone?: boolean }) {
  const t = useTranslations();
  if (total <= 1) return null;
  const size = phone ? "md" : "sm";
  return (
    <span
      className={css.pager}
      role="group"
      aria-label={t("web.tasks.taskPage.waitingRequestsLabel")}
    >
      <IconButton
        size={size}
        variant="ghost"
        icon={ChevronLeft}
        label={t("web.tasks.taskPage.previousRequest")}
        onClick={onPrevious}
      />
      <span className={css.pagerCount} aria-live="polite">
        <bdi>{t("web.tasks.taskPage.pagerPosition", { position, total })}</bdi>
      </span>
      <IconButton
        size={size}
        variant="ghost"
        icon={ChevronRight}
        label={t("web.tasks.taskPage.nextRequest")}
        onClick={onNext}
      />
    </span>
  );
}

export function TaskApprovalEvidence({
  approval,
  meanwhile,
}: {
  approval: NonNullable<Ask["approval"]>;
  meanwhile?: string;
}) {
  const t = useTranslations();
  const { values, preview, amount, payee, period, gate } = approval;
  const subline = [payee, period].filter(Boolean).join(" · ");
  const hasBlock =
    Boolean(values?.length) ||
    Boolean(amount || subline) ||
    Boolean(preview?.length);
  const hasDetails = hasBlock || Boolean(meanwhile) || Boolean(gate);
  if (!hasDetails) return null;
  return (
    <div className={css.evidence}>
      {hasBlock && (
        <ApprovalBlock
          values={values}
          amount={amount}
          payee={payee}
          period={period}
          preview={preview}
        />
      )}
      {gate && <p className={css.policy}>{gate}</p>}
      {meanwhile && (
        <p className={css.meanwhile}>
          {t.rich("web.tasks.taskPage.meanwhileColon", {
            meanwhile,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
      )}
    </div>
  );
}

export function QuestionFallback({ ask }: { ask: Ask }) {
  const t = useTranslations();
  if (!ask.fallback) return null;
  const fallback = ask.fallback;
  return (
    <p className={css.meanwhile} dir="auto">
      {ask.fallbackBy
        ? t.rich("web.tasks.taskPage.ifNoAnswerBy", {
            when: ask.fallbackBy,
            v: () => <bdi>{isolateValues(fallback)}</bdi>,
          })
        : t.rich("web.tasks.taskPage.ifNoAnswer", {
            v: () => <bdi>{isolateValues(fallback)}</bdi>,
          })}
    </p>
  );
}

/** Shared held/Undo/settled receipt for question answers, used in both the sheet and phone foot. */
export function TaskQuestionAnswerStatus({
  view,
  ask,
  undoRef,
  receiptRef,
  onUndoStart,
}: {
  view: TaskView;
  ask: Ask;
  undoRef?: React.RefObject<HTMLButtonElement | null>;
  receiptRef?: React.RefObject<HTMLSpanElement | null>;
  onUndoStart?: () => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const answer = view.answerRecord;
  if (!answer) return null;
  const busy = view.requestPending;
  const responder = isAskForReader(ask, view.scene.viewer)
    ? t("web.tasks.taskPage.you")
    : ask.answerer || view.scene.viewer;
  if (view.undoable && answer.due !== undefined) {
    return (
      <RequestRowHeld
        variant="line"
        verb={t("web.tasks.taskPage.answeredVerb")}
        detail={answer.words}
        until={answer.due}
        // The count runs on while a cut-off Undo waits for the network.
        paused={busy && !view.answerNote}
        undoDisabled={busy}
        undoRef={undoRef}
        onUndo={() => {
          if (busy) return;
          onUndoStart?.();
          view.undo();
        }}
      />
    );
  }
  const detail = format.list(
    [responder, answer.date, answer.channel].filter((part): part is string =>
      Boolean(part),
    ),
    "dot",
  );
  return (
    <div className={css.answerReceipt}>
      <span
        ref={receiptRef}
        role="status"
        tabIndex={-1}
        data-decision-receipt=""
        title={detail}
      >
        {t("web.tasks.taskPage.answeredValue", {
          answer: answer.words,
        })}
        <VisuallyHidden>{detail}</VisuallyHidden>
      </span>
    </div>
  );
}

export function approvalReadKey(view: TaskView, ask: Ask): string {
  const approval = ask.approval;
  return readFirstKey(
    "task-approval",
    view.spaceId,
    view.scene.id,
    ask.id,
    approval?.amount ?? "",
    approval?.payee ?? "",
    approval?.gate ?? "",
    JSON.stringify(approval?.values ?? []),
    JSON.stringify(approval?.preview ?? []),
  );
}

export function TaskQuestionControls({
  view,
  ask,
  onCloseSheet,
  hideFallback = false,
}: {
  view: TaskView;
  ask: Ask;
  onCloseSheet?: () => void;
  hideFallback?: boolean;
}) {
  const t = useTranslations();
  const singleKeys = useContext(FrameSingleKeys);
  const answer = view.answerRecord;
  const actor = useTaskActor(ask.who);
  const receipt = useRef<HTMLSpanElement>(null);
  const undoRef = useRef<HTMLButtonElement>(null);
  const options = useRef<HTMLDivElement>(null);
  const shouldFocus = useRef(false);

  useEffect(() => {
    if (!shouldFocus.current) return;
    if (view.requestPending) return;
    shouldFocus.current = false;
    if (view.requestError && !answer) return;
    if (answer) {
      if (view.undoable && undoRef.current) {
        undoRef.current.focus({ preventScroll: true });
      } else {
        receipt.current?.focus({ preventScroll: true });
      }
    } else {
      options.current?.querySelector("button")?.focus({ preventScroll: true });
    }
  }, [answer, view.undoable, view.requestError, view.requestPending]);

  const busy = view.requestPending;
  const writeOnly = !ask.optionOnly && !(ask.options && ask.options.length > 0);
  const ownOption = {
    id: "own",
    label: t("web.tasks.taskPage.writeOwnAnswer"),
    own: true as const,
  };
  return (
    <div className={css.stack} data-phone={view.phone || undefined}>
      <OutcomeLine
        outcome={
          view.requestError
            ? {
                kind: view.requestOutcomeKind ?? "refused",
                message: view.requestError,
              }
            : undefined
        }
      />
      <OutcomeLine outcome={view.answerNote} />
      {!answer && !hideFallback && <QuestionFallback ask={ask} />}
      <div className={css.questionOptions}>
        <div
          ref={options}
          inert={Boolean(answer) || busy}
          data-resolved={Boolean(answer) || undefined}
        >
          <AnswerOptions
            key={viewStateKey(
              ask.id,
              String(view.draftRestored),
              ...(ask.options?.map(({ id, label }) =>
                viewStateKey(id, label),
              ) ?? []),
            )}
            asker={{
              name: ask.who,
              bareName: ask.bareName ?? ask.name ?? ask.who,
              harness: ask.harness,
              tint: view.embedded ? actor?.tint : undefined,
            }}
            variant="stacked"
            disabled={busy}
            shortcuts={singleKeys}
            className={css.options}
            data-phone={view.phone || undefined}
            options={
              ask.optionOnly
                ? (ask.options ?? [])
                : [...(ask.options ?? []), ownOption]
            }
            labels={{
              ownAnswerSubmit: t("web.tasks.taskPage.sendAnswer"),
            }}
            draft={ask.optionOnly ? undefined : (view.answerDraft ?? "")}
            keepOpenOnPick
            initialState={
              !ask.optionOnly && (view.answerDraft || (view.phone && writeOnly))
                ? { kind: "editor", option: ownOption }
                : undefined
            }
            onDraftChange={(text) => {
              view.setRequestDraft(ask, text);
            }}
            onCancelEditor={view.phone && writeOnly ? onCloseSheet : undefined}
            onPick={({ option, text }) => {
              if (busy) return;
              if (text !== undefined) {
                view.answer(ask, { text });
              } else if (option.id !== "own") {
                shouldFocus.current = true;
                view.answer(ask, { optionId: option.id, hold: true });
              }
            }}
          />
        </div>
        <TaskQuestionAnswerStatus
          view={view}
          ask={ask}
          undoRef={undoRef}
          receiptRef={receipt}
          onUndoStart={() => {
            shouldFocus.current = true;
          }}
        />
      </div>
    </div>
  );
}

export function ReadOnlyRequestDrafts({
  view,
  hideQuestion = false,
}: {
  view: TaskView;
  hideQuestion?: boolean;
}) {
  const t = useTranslations();
  return view.readOnlyRequestDrafts.map(({ id, title, text, kind, payment }) =>
    kind === "answer" ? (
      <UnsentWords
        key={id}
        title={hideQuestion ? undefined : title}
        words={text}
        phone={view.phone}
        onDismiss={() => {
          view.discardRequestDraft(id);
        }}
      />
    ) : (
      <Field key={id} className={css.form}>
        {!hideQuestion && (
          <FieldLabel>
            <q dir="auto">{title}</q>
          </FieldLabel>
        )}
        <Textarea
          aria-label={t("web.tasks.taskReview.whyDecline")}
          value={text}
          rows={3}
          readOnly
        />
        <div className={css.answerReceipt}>
          <Button variant="primary" size={view.buttonSize} disabled>
            {payment
              ? t("web.tasks.taskPage.declinePayment")
              : t("web.tasks.taskPage.declineApproval")}
          </Button>
          <Button
            variant="ghost"
            size={view.buttonSize}
            onClick={() => {
              view.discardRequestDraft(id);
            }}
          >
            {t("web.tasks.taskPage.dismiss")}
          </Button>
        </div>
      </Field>
    ),
  );
}

/** Shared approval receipt markup with focus target and responder metadata. */
export function ApprovalReceipt({ view, ask }: { view: TaskView; ask: Ask }) {
  const t = useTranslations();
  const format = useFormats();
  const { answerRecord } = view;
  if (!answerRecord) return null;
  const responder = isAskForReader(ask, view.scene.viewer)
    ? t("web.tasks.taskPage.you")
    : ask.answerer || view.scene.viewer;
  return (
    <div className={css.receiptBlock}>
      <p
        className={css.receiptLine}
        role="status"
        tabIndex={-1}
        data-decision-receipt=""
      >
        {format.list(
          [
            answerRecord.words,
            responder,
            answerRecord.date,
            answerRecord.channel,
          ].filter((part): part is string => Boolean(part)),
          "dot",
        )}
      </p>
      {answerRecord.reason && (
        <p className={css.receiptReason}>{answerRecord.reason}</p>
      )}
    </div>
  );
}

export function TaskApprovalControls({
  view,
  ask,
  initialDeclining = false,
  onCancelDecline,
}: {
  view: TaskView;
  ask: Ask;
  initialDeclining?: boolean;
  onCancelDecline?: () => void;
}) {
  return (
    <ScopedApproval
      key={`${view.approvalKey || ask.id}:${initialDeclining ? "decline" : "ask"}`}
      view={view}
      ask={ask}
      initialDeclining={initialDeclining}
      onCancelDecline={onCancelDecline}
    />
  );
}

function ScopedApproval({
  view,
  ask,
  initialDeclining = false,
  onCancelDecline,
}: {
  view: TaskView;
  ask: Ask;
  initialDeclining?: boolean;
  onCancelDecline?: () => void;
}) {
  const tooSoon = usePressHold(ask.id);
  const t = useTranslations();
  const [picked, setDeclining] = useState<boolean | undefined>(
    initialDeclining ? true : undefined,
  );
  const reason = view.approvalDraft ?? "";
  // A reason kept from before a reload opens the form again, without taking focus.
  const [reopened, setReopened] = useState(false);
  // Latched, so deleting those words leaves the form open.
  if (!reopened && reason) setReopened(true);
  const declining = picked ?? reopened;
  const declineTrigger = useRef<HTMLButtonElement>(null);
  const approval = ask.approval;
  if (!approval) return null;
  const declineAction =
    approval.amount && !approval.values?.length
      ? t("web.tasks.taskPage.declinePayment")
      : t("web.tasks.taskPage.declineApproval");
  const eligible = view.canApprovePayment || view.canAcceptFocusedPayment;
  const { answerRecord } = view;
  const busy = view.requestPending;
  const readKey = approvalReadKey(view, ask);
  const cancelDecline = () => {
    view.discardRequestDraft(ask.id);
    if (onCancelDecline) {
      onCancelDecline();
      return;
    }
    setDeclining(false);
    requestAnimationFrame(() => {
      declineTrigger.current?.focus({ preventScroll: true });
    });
  };

  return (
    <div className={css.content}>
      <TaskApprovalEvidence approval={approval} meanwhile={ask.meanwhile} />
      <TextEnd textKey={readKey} />
      <OutcomeLine outcome={view.answerNote} />
      <OutcomeLine
        outcome={
          view.requestError
            ? {
                kind: view.requestOutcomeKind ?? "refused",
                message: view.requestError,
              }
            : undefined
        }
      />
      {answerRecord ? (
        <ApprovalReceipt view={view} ask={ask} />
      ) : declining && (view.canDeclinePayment || view.approvalPending) ? (
        <form
          noValidate
          className={css.form}
          onSubmit={(event) => {
            event.preventDefault();
            if (busy) return;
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
              cancelDecline();
            }
          }}
        >
          <Field>
            <FieldLabel>{t("web.tasks.taskReview.whyDecline")}</FieldLabel>
            <Textarea
              autoFocus={picked}
              disabled={busy}
              value={reason}
              onChange={(event) => {
                view.setRequestDraft(ask, event.target.value);
              }}
            />
          </Field>
          <div className={css.actions} data-phone={view.phone || undefined}>
            <Button
              variant="primary"
              size={view.buttonSize}
              type="submit"
              disabled={!view.canDeclinePayment || busy}
            >
              {declineAction}
            </Button>
            <Button
              variant="ghost"
              size={view.buttonSize}
              disabled={!view.canDeclinePayment || busy}
              onClick={cancelDecline}
            >
              {t("web.tasks.taskPage.backAction")}
            </Button>
          </div>
        </form>
      ) : (
        <div className={css.actions} data-phone={view.phone || undefined}>
          {view.canDeclinePayment && (
            <Button
              ref={declineTrigger}
              size={view.buttonSize}
              disabled={busy}
              onClick={() => {
                setDeclining(true);
              }}
            >
              {t("web.tasks.taskReview.declineEllipsis")}
            </Button>
          )}
          {view.approvalHandoff ? (
            <Button
              render={<a href={view.approvalHandoff} />}
              onClick={(event) => {
                if (view.approvalHandoff)
                  followRouteLink(event, view.approvalHandoff, view.navigate);
              }}
              variant="primary"
              size={view.buttonSize}
              data-approval-approve=""
              data-main-action=""
            >
              {t("web.tasks.taskPage.continueToApproval")}
            </Button>
          ) : (
            eligible && (
              <ReadFirstButton
                textKey={readKey}
                variant="primary"
                size={view.buttonSize}
                data-approval-approve=""
                data-main-action=""
                disabled={busy}
                onClick={(event) => {
                  if (busy || !isTextRead(readKey) || tooSoon(event.detail > 0))
                    return;
                  if (view.canApprovePayment)
                    view.decidePayment("approve_request");
                  else view.setStepUp(true);
                }}
              >
                {t("web.tasks.taskPage.approveAct")}
              </ReadFirstButton>
            )
          )}
        </div>
      )}
    </div>
  );
}

export function ReadOnlyTaskRequestDetail({
  ask,
  compact,
  unavailableReason,
  availability,
  age,
}: {
  ask: Ask;
  compact?: boolean;
  unavailableReason?: string | false;
  availability: TaskView["availability"];
  age?: string;
}) {
  const t = useTranslations();
  if (unavailableReason) {
    return (
      <>
        {age && (
          <span dir="auto">
            {t.rich("web.tasks.taskPage.askedAgeAgoRich", {
              age,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        )}
        {availability === "read-only" ? (
          <CapabilityLine cause="read-only">{unavailableReason}</CapabilityLine>
        ) : (
          <p className={css.meanwhile}>{unavailableReason}</p>
        )}
      </>
    );
  }
  if (ask.kind === "approval" && ask.approval) {
    return (
      <TaskApprovalEvidence
        approval={ask.approval}
        meanwhile={compact ? undefined : ask.meanwhile}
      />
    );
  }
  const options = ask.options?.length ? (
    <ul className={css.readOnlyOptions} data-compact={compact || undefined}>
      {ask.options.map(({ id, label, recommended }) => (
        <li key={id}>
          {label}
          {recommended &&
            t("web.tasks.taskPage.whoRecommendsSuffix", { who: ask.who })}
        </li>
      ))}
    </ul>
  ) : null;
  if (compact)
    return (
      <>
        {options}
        <QuestionFallback ask={ask} />
      </>
    );
  return (
    <>
      {options}
      <QuestionFallback ask={ask} />
      {ask.meanwhile && <p className={css.meanwhile}>{ask.meanwhile}</p>}
    </>
  );
}
