"use client";

import { WaitingHint } from "@lorebay/ui/waiting-card";
import { ReasonForm } from "../../requests/waiting-on-you/decision-reason";
import { DecisionActions } from "../../requests/waiting-on-you/decision-view";
import { InlineDecision } from "../../requests/waiting-on-you/inline-decision";
import { ResultVerdictActions } from "../../requests/waiting-on-you/result-verdict";
import { Button } from "@lorebay/ui/button";
import { CheckPipsTrack } from "@lorebay/ui/check-pips";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Link } from "@lorebay/ui/link";
import {
  viewStateKey,
  allowedRouteHref,
} from "../../../../shell/route-navigation";
import { RequestTarget } from "../../requests/request-target";
import { needsStepUp } from "../../requests/request";
import { ProofCheck } from "../../requests/step-up/evidence";
import {
  canDecideResult,
  claimedChecks,
  goalConfirmationKey,
  resultAuthorityKey,
} from "../../requests/step-up/model";
import { ResultReview } from "../../requests/waiting-on-you/review-evidence";
import {
  questionBinding,
  questionBindingKey,
  taskDeclineDetails,
  taskResultFor,
  type QuestionBinding,
  type QuestionPick,
} from "../../tasks/task-page/model";
import { verifiedStamp } from "../task-live-view/result-panel";
import { Notice } from "@lorebay/ui/notice";

import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import {
  RecordHarness,
  RecordMark,
  type RoadActor,
} from "@lorebay/ui/goal-live-road";
import { AgentHarness, Mark, useActor } from "./actors";
import { findThing, type Ask, type ResultFile, type Thing } from "./records";
import type { LiveView } from "./view-model";
import css from "./panel-content.module.css";

export function PersonLine({
  name,
  actor,
  children,
}: {
  name: string;
  actor?: RoadActor;
  children?: ReactNode;
}) {
  return (
    <span className={css.person}>
      {actor ? <RecordMark actor={actor} /> : <Mark name={name} />}
      <span>
        <strong>{name}</strong>{" "}
        {actor ? <RecordHarness actor={actor} /> : <AgentHarness name={name} />}
        {children}
      </span>
    </span>
  );
}

export function FileRecords({ files }: { files: readonly ResultFile[] }) {
  return (
    <ul className={css.fileRecords}>
      {files.map((file) => {
        return (
          <li key={file.name}>
            <span className={css.fileFigure}>
              <FileThumbnail preview={file.preview} size="xs" />
            </span>
            <span>
              <strong>{file.name}</strong>
              {file.kind && <small>{file.kind}</small>}
            </span>
          </li>
        );
      })}
    </ul>
  );
}

function ApprovalTarget({ view, ask }: { view: LiveView; ask: Ask }) {
  const { request } = ask;
  return (
    <section className={css.target} aria-label="Payment decision">
      <p className={css.context}>Payment · {request.target.title}</p>
      <strong className={css.amount}>{request.amount}</strong>
      <p className={css.paragraph}>
        {request.payee}
        {request.approvalPeriod && ` · ${request.approvalPeriod}`}
      </p>
      {request.askBefore && (
        <p className={css.paragraph}>
          <strong>Blocking · Ask before</strong>
          <br />
          {request.askBefore}
        </p>
      )}
      <p className={css.paragraph}>{request.effect}</p>
      {request.target.title !== view.scene.goal && (
        <p className={css.paragraph}>Goal · {view.scene.goal}</p>
      )}
    </section>
  );
}

function ResultTarget({ ask, result }: { ask: Ask; result?: Thing }) {
  const { request } = ask;
  const checks = request.result?.checks;
  return (
    <section className={css.target} aria-label="Result to review">
      <p className={css.context}>Result</p>
      <h3>{request.result?.name ?? request.target.title}</h3>
      <p className={css.paragraph}>
        {result ? `Version ${String(result.revision ?? 2)}` : undefined}
        {result?.state === "review" && " · To review"}
      </p>
      {checks && (
        <p className={css.resultTrust} data-result-tested="">
          <span>
            Tested · {checks.passed} of {checks.total} checked
          </span>
          {result?.testStates && (
            <CheckPipsTrack
              className={css.resultPips}
              states={result.testStates}
            />
          )}
        </p>
      )}
      {result?.files && <FileRecords files={result.files} />}
      {request.result?.fact && (
        <p className={css.paragraph}>{request.result.fact}</p>
      )}
    </section>
  );
}

function AnswerReceipt({ view, ask }: { view: LiveView; ask: Ask }) {
  const result = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    result.current?.focus({ preventScroll: true });
  }, []);
  const receipt = view.receiptFor(ask.id);
  if (!receipt) return null;
  const progress =
    view.receipt?.ask === ask.id ? view.receipt.stage : "Addressed";
  return (
    <div className={css.receipt} role="status" ref={result} tabIndex={-1}>
      <strong>{receipt.text}</strong>
      <PersonLine
        name={receipt.actor}
      >{` · ${receipt.channel} · ${receipt.time}`}</PersonLine>
      <ol className={css.receiptSteps} aria-label="Answer receipts">
        <li>Answered</li>
        {!ask.request.person && progress !== "Answered" && (
          <li>Picked up by {ask.who}</li>
        )}
        {!ask.request.person &&
          progress === "Addressed" &&
          receipt.addressedHref && (
            <li>
              Addressed ·{" "}
              <Link
                href={allowedRouteHref(
                  view.webBase,
                  view.navigation,
                  receipt.addressedHref,
                  undefined,
                  { spaceId: view.scene.spaceId },
                )}
                render={
                  allowedRouteHref(
                    view.webBase,
                    view.navigation,
                    receipt.addressedHref,
                    undefined,
                    { spaceId: view.scene.spaceId },
                  ) ? undefined : (
                    <span />
                  )
                }
              >
                {receipt.addressed}
              </Link>
            </li>
          )}
      </ol>
    </div>
  );
}

function HeldAnswer({
  view,
  ask,
  onUndo,
}: {
  view: LiveView;
  ask: Ask;
  onUndo: (pick: QuestionPick) => void;
}) {
  const undo = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    undo.current?.focus({ preventScroll: true });
  }, []);
  const held = view.heldFor(ask.id);
  if (!held?.answer.optionId || !held.answer.question) return null;
  const { question: subject, optionId } = held.answer;
  return (
    <div className={css.receipt}>
      <p role="status">
        <strong>{held.answer.answer}</strong> · Answer held
      </p>
      <p className={css.paragraph}>Records in {held.seconds} s</p>
      <Button
        ref={undo}
        size="page-action"
        onClick={() => {
          onUndo({ subject, optionId });
        }}
      >
        Undo
      </Button>
    </div>
  );
}

function QuestionOptions({
  view,
  ask,
  restore,
  subject,
  compact,
}: {
  view: LiveView;
  ask: Ask;
  restore?: QuestionPick;
  subject: QuestionBinding;
  compact: boolean;
}) {
  const actor = useActor(ask.who);
  const options = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (
      !restore ||
      questionBindingKey(restore.subject) !== questionBindingKey(subject)
    )
      return;
    const option = options.current?.querySelector<HTMLElement>(
      `[data-answer-option="${CSS.escape(restore.optionId)}"]`,
    );
    option?.focus({ preventScroll: true });
  }, [restore, subject]);
  return (
    <div ref={options}>
      <InlineDecision
        navigation={view.navigation}
        request={ask.request}
        askerTint={actor.tint}
        phone={view.phone}
        answerLayout={view.phone ? (compact ? "compact" : "phone") : undefined}
        shortcuts={!view.phone && view.shortcuts}
        holdKeyboardPicks
        onDecision={(verb, answer, picked, details) => {
          view.decide(
            ask,
            {
              verb,
              answer,
              picked,
              optionId: details?.pickedOptionId,
              question: subject,
            },
            `${verb} · ${answer}`,
          );
        }}
      />
    </div>
  );
}

function QuestionDetails({ ask, view }: { ask: Ask; view: LiveView }) {
  const { target, meanwhile } = ask.request;
  const currentWork = meanwhile ?? ask.line;
  return (
    <>
      {ask.why && <p className={css.paragraph}>{ask.why}</p>}
      <dl className={css.questionDetails} data-phone={view.phone || undefined}>
        {currentWork && (
          <div>
            <dt>Meanwhile</dt>
            <dd>
              <q>{currentWork}</q>
            </dd>
          </div>
        )}
        {ask.fallback && (
          <div>
            <dt>If no answer</dt>
            <dd>
              <q>{ask.fallback}</q>
            </dd>
          </div>
        )}
        <div>
          <dt>Where</dt>
          <dd>
            <RequestTarget target={target} navigation={view.navigation} />
          </dd>
        </div>
      </dl>
    </>
  );
}

export function RequestPanel({
  view,
  ask,
  frame,
  compactFoot = false,
}: {
  view: LiveView;
  ask: Ask;
  compactFoot?: boolean;
  frame: (
    title: string,
    context: ReactNode,
    body: ReactNode,
    foot?: ReactNode,
  ) => ReactNode;
}) {
  const [notYet, setNotYet] = useState(false);
  const [restore, setRestore] = useState<QuestionPick>();
  const { request } = ask;
  const question = request.kind === "Question";
  const subject =
    question &&
    questionBinding(view.namespace, view.scene.spaceId, view.scene.id, {
      id: request.id,
      version: request.submittedVersion,
      wording: request.question,
      options: request.options,
    });
  const confirmation = request.goalAction === "confirm";
  const providing = request.goalAction === "provide";
  const providedEffect = providing ? (request.effect ?? ask.why) : undefined;
  const review = request.kind === "Review" && !request.goalAction;
  const result = review
    ? ask.about
        .map((id) => findThing(view.scene, id))
        .find((thing) => thing?.files?.length)
    : undefined;
  const info = confirmation
    ? view.confirmation?.request?.id === ask.id
      ? view.confirmation
      : ask.request.achievement
    : undefined;
  const preview = info?.preview;
  const revision = preview?.revision;
  const receipt = view.receiptFor(ask.id);
  const held = view.heldFor(ask.id);
  const canDecide = !receipt && view.canDecide(ask.id);
  const claims = preview ? claimedChecks(preview) : [];
  const canConfirm =
    canDecide &&
    revision !== undefined &&
    info?.revision === revision &&
    claims.length === 0 &&
    !needsStepUp(request);
  const taskId = ask.targetId;
  const full =
    request.target.section === "tasks" && taskId
      ? taskResultFor(
          ask.taskResult,
          view.scene.spaceId,
          taskId,
          request.submittedVersion,
        )
      : undefined;
  const permitsResult = (
    operation: "accept_task" | "return_task" | "decline_task",
  ) =>
    !!full &&
    !!taskId &&
    canDecideResult(
      ask.resultAuthority,
      request.id,
      taskId,
      full.task.result.version,
      operation,
      false,
    );
  const handoff = !!request.stepUpHref && view.canStepUp(ask.id);
  const decisionKey = viewStateKey(
    ask.id,
    request.kind,
    request.submittedVersion,
    info?.revision,
    preview && goalConfirmationKey(preview),
    canDecide,
    resultAuthorityKey(ask.resultAuthority),
    request.stepUpHref,
    needsStepUp(request),
  );
  const attempted = useRef<string | undefined>(undefined);
  const [refusal, setRefusal] = useState<{ key: string; words: string }>();
  const title = confirmation
    ? "Confirm achievement"
    : request.kind === "Approval" && request.askBefore
      ? "Confirm payment"
      : question
        ? `“${request.question}”`
        : ask.title;
  const detail = (
    <>
      {receipt && view.phone && <AnswerReceipt view={view} ask={ask} />}
      {title !== ask.title && !confirmation && !question && (
        <p className={css.paragraph}>
          <q>{ask.title}</q>
        </p>
      )}
      {request.kind === "Approval" && <ApprovalTarget view={view} ask={ask} />}
      {providing && (
        <section className={css.target}>
          <strong>{request.target.title}</strong>
          {providedEffect && <p className={css.paragraph}>{providedEffect}</p>}
        </section>
      )}
      {preview && (
        <section className={css.confirmation} aria-label="Checks and evidence">
          <ul className={css.evidenceList}>
            {preview.checks.map((check) => (
              <ProofCheck
                key={check.key}
                check={check}
                base={view.webBase}
                navigation={view.navigation}
                spaceId={view.scene.spaceId}
                checked={false}
                mayCheck={false}
                disabled
                onCheck={() => {}}
              />
            ))}
          </ul>
          {preview.effects.map((effect, index) => (
            <p key={index}>{effect}</p>
          ))}
          {!!preview.spend.length && (
            <section aria-label="Reported spend">
              {preview.spend.map((line, index) => (
                <p key={index}>{line}</p>
              ))}
            </section>
          )}
        </section>
      )}
      {review &&
        (full ? (
          <ResultReview
            review={full}
            navigation={view.navigation}
            spaceId={view.scene.spaceId}
            verifiedStamp={verifiedStamp}
          />
        ) : (
          <ResultTarget ask={ask} result={result} />
        ))}
      {question && <QuestionDetails ask={ask} view={view} />}
      {refusal?.key === decisionKey && (
        <Notice tone="danger" role="alert">
          {refusal.words}
        </Notice>
      )}
      {!confirmation && !question && (
        <div className={css.group}>
          {(ask.why ?? ask.line) !== providedEffect && (
            <p className={css.paragraph}>{ask.why ?? ask.line}</p>
          )}
          {ask.why && ask.line !== ask.why && ask.line !== providedEffect && (
            <p className={css.paragraph}>{ask.line}</p>
          )}
          {ask.fallback && <p className={css.paragraph}>{ask.fallback}</p>}
        </div>
      )}
      {!receipt && !canDecide && (ask.waitsOn || confirmation) && (
        <PersonLine name={ask.waitsOn ?? view.scene.owner ?? view.scene.reader}>
          {" "}
          decides
        </PersonLine>
      )}
    </>
  );

  const decision = (
    <DecisionActions
      key={decisionKey}
      request={request}
      navigation={view.navigation}
      phone={view.phone}
      presentation={compactFoot ? "compact-record" : "record"}
      stacked={!compactFoot || Boolean(request.stepUpHref)}
      decide={(verb, answer, _pointer, details) => {
        if (verb === "Confirmed") {
          if (!canConfirm || !revision || attempted.current === decisionKey)
            return;
          attempted.current = decisionKey;
          view.onStepUpDecision({
            requestId: request.id,
            channel: "on the web",
            action: "confirm",
            version: revision,
            passes: [],
          });
          return;
        }
        const text =
          details?.message ?? (answer ? `${verb} · ${answer}` : verb);
        view.decide(ask, { verb, answer, reason: details?.reason }, text);
      }}
    />
  );
  const actions = receipt ? (
    view.phone ? undefined : (
      <AnswerReceipt view={view} ask={ask} />
    )
  ) : !canDecide ? undefined : held ? (
    <HeldAnswer
      view={view}
      ask={ask}
      onUndo={(label) => {
        setRestore(label);
        view.undo(label);
      }}
    />
  ) : question && handoff ? (
    decision
  ) : question ? (
    subject &&
    !needsStepUp(request) && (
      <QuestionOptions
        key={questionBindingKey(subject)}
        view={view}
        ask={ask}
        subject={subject}
        restore={restore}
        compact={compactFoot}
      />
    )
  ) : review && full ? (
    <div data-result-verdicts="">
      {handoff && (
        <DecisionActions
          request={{ ...request, stepUpScope: undefined }}
          phone={view.phone}
          navigation={view.navigation}
          presentation="record"
          decide={() => {}}
        />
      )}
      <ResultVerdictActions
        asker={ask.who}
        currentTaskKey={
          request.target.section === "tasks"
            ? request.target.objectKey
            : undefined
        }
        phone={view.phone}
        stacked={!compactFoot}
        fill={compactFoot}
        actionSize="page-action"
        actionDensity={view.phone ? undefined : "compact"}
        stickyFooter={compactFoot}
        acceptLabel={`Accept version ${String(full.task.result.version)}`}
        key={decisionKey}
        editorKeys={{ changes: decisionKey, decline: decisionKey }}
        canAccept={permitsResult("accept_task")}
        canRequestChanges={permitsResult("return_task")}
        canDecline={permitsResult("decline_task")}
        onDecide={(decision, reason, _pointer, details) => {
          const operation = {
            accepted: "accept_task",
            changes: "return_task",
            declined: "decline_task",
          } as const;
          if (
            !permitsResult(operation[decision]) ||
            attempted.current === decisionKey
          )
            return;
          const decline =
            decision === "declined"
              ? taskDeclineDetails(
                  details,
                  request.target.objectKey ?? "",
                  view.duplicateTaskKeys,
                )
              : undefined;
          if (decision === "declined" && !decline) {
            setRefusal({
              key: decisionKey,
              words:
                "Choose a reason and enter another task in this space for a duplicate.",
            });
            return;
          }
          attempted.current = decisionKey;

          const verb = {
            accepted: "Accepted",
            changes: "Changes requested",
            declined: "Declined",
          }[decision];
          const answer = request.result?.name ?? request.target.title;
          view.decide(
            ask,
            {
              verb,
              answer,
              operation: operation[decision],
              reason: decision === "declined" ? undefined : reason,
              details: {
                ...(decline ?? details),
                version: full.task.result.version,
              },
            },
            `${verb} · ${reason ?? answer}`,
          );
        }}
      />
    </div>
  ) : review ? (
    handoff && (
      <DecisionActions
        request={{ ...request, stepUpScope: undefined }}
        phone={view.phone}
        navigation={view.navigation}
        presentation="record"
        decide={() => {}}
      />
    )
  ) : handoff ? (
    decision
  ) : confirmation && notYet ? (
    <ReasonForm
      key={decisionKey}
      form={{
        label: "What remains?",
        variant: "required",
        options: [],
        hint: `${ask.who} gets your words at its next call.`,
        submit: "Keep goal open",
      }}
      phone={view.phone}
      actionSize="page-action"
      actionDensity={view.phone ? undefined : "compact"}
      stacked={view.phone && !compactFoot}
      stickyFooter={compactFoot}
      send={(reason) => {
        if (reason)
          view.decide(
            ask,
            { verb: "Not yet", answer: reason, reason },
            `Not yet · ${reason}`,
          );
      }}
      cancel={() => {
        setNotYet(false);
      }}
    />
  ) : confirmation && !canConfirm ? (
    <div
      className={css.confirmationVerdicts}
      data-compact={compactFoot || undefined}
    >
      <p className={css.context} role="status">
        {!preview || !revision
          ? "Check evidence unavailable"
          : claims.length > 0
            ? `${String(claims.length)} to check on the confirmation page`
            : "Owner approval required"}
      </p>
      <Button
        variant="primary"
        size="page-action"
        density={view.phone ? undefined : "compact"}
        disabled
      >
        Confirm achieved
      </Button>
      <Button
        size="page-action"
        density={view.phone ? undefined : "compact"}
        onClick={() => {
          setNotYet(true);
        }}
      >
        Not yet…
      </Button>
    </div>
  ) : request.kind === "Approval" && !view.phone ? (
    <div data-payment-verdicts="">{decision}</div>
  ) : (
    decision
  );
  return frame(
    title,
    <PersonLine name={ask.who}>
      {ask.verb && ` ${ask.verb}`}
      {ask.age && ` · ${ask.age}`}
    </PersonLine>,
    detail,
    actions && (
      <>
        {actions}
        {canDecide && !held && <WaitingHint>{ask.hint}</WaitingHint>}
      </>
    ),
  );
}
