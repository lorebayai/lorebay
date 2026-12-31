"use client";

import {
  confirmationProofWords,
  confirmationWords,
} from "./confirmation-words";
import {
  paymentDetails,
  paymentValues,
  receiptChannel,
  receiptText,
  receiptTime,
} from "./receipt-text";
import { useFormats } from "@lorebay/ui/format";
import { outlineWords } from "../outline-words";
import { isolateText } from "../task-live-view/model";
import { useTranslations } from "#translator";
import { WaitingHint } from "@lorebay/ui/waiting-card";
import { ReasonForm } from "../../requests/waiting-on-you/decision-reason";
import { DecisionActions } from "../../requests/waiting-on-you/decision-view";
import { InlineDecision } from "../../requests/waiting-on-you/inline-decision";
import { ResultVerdictActions } from "../../requests/waiting-on-you/result-verdict";
import { Button } from "@lorebay/ui/button";
import { CheckPipsTrack } from "@lorebay/ui/check-pips";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Link } from "@lorebay/ui/link";
import { requestKindLabel } from "@lorebay/ui/request-chip";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  viewStateKey,
  allowedRouteHref,
  followRouteLink,
} from "../../../../shell/route-navigation";
import { RequestTarget } from "../../requests/request-target";
import { needsStepUp } from "../../requests/request";
import { ProofCheck } from "../../requests/step-up/evidence";
import { usePressHold } from "../../requests/use-press-hold";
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
  words,
  children,
}: {
  name: string;
  actor?: RoadActor;
  words?: (person: ReactNode) => ReactNode;
  children?: ReactNode;
}) {
  const person = (
    <>
      <strong>
        <bdi>{name}</bdi>
      </strong>{" "}
      {actor ? <RecordHarness actor={actor} /> : <AgentHarness name={name} />}
    </>
  );
  return (
    <span className={css.person}>
      {actor ? <RecordMark actor={actor} /> : <Mark name={name} />}
      <span>
        {words ? words(person) : person}
        {children}
      </span>
    </span>
  );
}

const fileKindKeys = {
  Document: "web.goalOutlines.file.document",
  Email: "web.goalOutlines.file.email",
  Spreadsheet: "web.goalOutlines.file.spreadsheet",
} as const;

export function PersonAttribution({
  name,
  date,
  revision,
  agent,
}: {
  name: string;
  date?: string;
  revision?: number;
  agent?: boolean;
}) {
  const t = useTranslations();
  const actor = useActor(name);
  const words = (person: ReactNode) =>
    t.rich("web.goalOutlines.chapter.attribution", {
      person: () => person,
      date: () => <bdi>{date}</bdi>,
      hasDate: date ? "yes" : "no",
      revision: revision ?? 0,
    });
  return agent && !actor.harness && !actor.tint ? (
    words(<bdi>{name}</bdi>)
  ) : (
    <PersonLine name={name} actor={actor} words={words} />
  );
}

export function OpenRequestLink({
  href,
  view,
}: {
  href: string;
  view: LiveView;
}) {
  const t = useTranslations();
  return (
    <Button
      size={view.phone ? "touch" : "page-action"}
      render={<a href={href} />}
      onClick={(event) => {
        followRouteLink(event, href, view.navigate);
      }}
    >
      {outlineWords.openRequest(t)}
    </Button>
  );
}

export function FileRecords({ files }: { files: readonly ResultFile[] }) {
  const t = useTranslations();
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
              {file.kind && <small>{t(fileKindKeys[file.kind])}</small>}
            </span>
          </li>
        );
      })}
    </ul>
  );
}

function ApprovalTarget({ view, ask }: { view: LiveView; ask: Ask }) {
  const t = useTranslations();
  const { request } = ask;
  return (
    <section
      className={css.target}
      data-flat
      aria-label={t("web.goalOutlines.request.paymentDecision")}
    >
      <p className={css.context}>
        {t("web.goalOutlines.request.paymentFor", {
          title: isolateText(request.target.title),
        })}
      </p>
      <strong className={css.amount}>{request.amount}</strong>
      <p className={css.paragraph}>
        {request.approvalPeriod
          ? t("web.goalOutlines.request.payeePeriod", {
              payee: request.payee ?? "",
              period: request.approvalPeriod,
            })
          : request.payee}
      </p>
      {request.askBefore && (
        <p className={css.paragraph}>
          <strong>{t("web.goalOutlines.request.blocking")}</strong>
          <br />
          {request.askBefore}
        </p>
      )}
      <p className={css.paragraph}>{request.effect}</p>
      {request.target.title !== view.scene.goal && (
        <p className={css.paragraph}>
          {t("web.goalOutlines.request.forGoal", {
            title: isolateText(view.scene.goal),
          })}
        </p>
      )}
    </section>
  );
}

function ResultTarget({ ask, result }: { ask: Ask; result?: Thing }) {
  const t = useTranslations();
  const { request } = ask;
  const checks = request.result?.checks;
  return (
    <section
      className={css.target}
      data-flat
      aria-label={t("web.goalOutlines.request.reviewResult")}
    >
      <p className={css.context}>{t("web.goalOutlines.request.result")}</p>
      <h3>{request.result?.name ?? request.target.title}</h3>
      <p className={css.paragraph}>
        {result &&
          t("web.goalOutlines.request.resultVersion", {
            state: result.state ?? "",
            version: result.revision ?? 2,
          })}
      </p>
      {checks && (
        <p className={css.resultTrust} data-result-tested="">
          <span>{t("web.goalOutlines.request.tested", checks)}</span>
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
  const t = useTranslations();
  const formats = useFormats();
  const result = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    result.current?.focus({ preventScroll: true });
  }, []);
  const receipt = view.receiptFor(ask.id);
  if (!receipt) return null;
  const progress =
    view.receipt?.ask === ask.id ? view.receipt.stage : "addressed";
  const recordId = receipt.addressedRecordId;
  const chapter =
    recordId &&
    view.scene.chapters.find(({ things }) =>
      things.some(({ id }) => id === recordId),
    );
  const addressedHref =
    chapter && recordId
      ? allowedRouteHref(
          view.webBase,
          view.navigation,
          view.scene.liveHref +
            `?at=${encodeURIComponent(chapter.id)}#${encodeURIComponent(recordId)}`,
          undefined,
          { spaceId: view.scene.spaceId },
        )
      : undefined;
  const time = receiptTime(formats, receipt);
  return (
    <div className={css.receipt} role="status" ref={result} tabIndex={-1}>
      <strong>{receiptText(t, formats, receipt)}</strong>
      <PersonLine name={receipt.actor}>
        {t("web.goalOutlines.request.channelTime", {
          channel: receiptChannel(t, receipt),
          time,
          timed: time ? "yes" : "no",
        })}
      </PersonLine>
      <ol
        className={css.receiptSteps}
        aria-label={t("web.goalOutlines.request.answerReceipts")}
      >
        <li>{t("web.goalOutlines.request.answered")}</li>
        {!ask.request.person && progress !== "answered" && (
          <li>
            {t.rich("web.goalOutlines.request.pickedUp", {
              who: ask.who,
              name: (text) => <bdi>{text}</bdi>,
            })}
          </li>
        )}
        {!ask.request.person && progress === "addressed" && addressedHref && (
          <li>
            {t.rich("web.goalOutlines.request.addressed", {
              link: () => (
                <Link
                  href={addressedHref}
                  onClick={(event) => {
                    followRouteLink(event, addressedHref, view.navigate);
                  }}
                >
                  {receipt.addressed}
                </Link>
              ),
            })}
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
  const t = useTranslations();
  const formats = useFormats();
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
        {t.rich("web.goalOutlines.request.answerHeld", {
          answer: () => (
            <strong>
              <bdi>{held.answer.answer}</bdi>
            </strong>
          ),
        })}
      </p>
      <p className={css.paragraph}>
        {outlineWords.recordsIn(t, { seconds: formats.number(held.seconds) })}
      </p>
      <Button
        ref={undo}
        data-testid="goal-answer-undo"
        size="page-action"
        onClick={() => {
          onUndo({ subject, optionId });
        }}
      >
        {outlineWords.undo(t)}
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
          view.decide(ask, {
            verb,
            answer,
            picked,
            optionId: details?.pickedOptionId,
            question: subject,
          });
        }}
      />
    </div>
  );
}

function QuestionDetails({ ask, view }: { ask: Ask; view: LiveView }) {
  const t = useTranslations();
  const { target, meanwhile } = ask.request;
  const currentWork = meanwhile ?? ask.line;
  return (
    <>
      {ask.why && <p className={css.paragraph}>{ask.why}</p>}
      <dl className={css.questionDetails} data-phone={view.phone || undefined}>
        {currentWork && (
          <div>
            <dt>{outlineWords.meanwhile(t)}</dt>
            <dd>
              <q>{currentWork}</q>
            </dd>
          </div>
        )}
        {ask.fallback && (
          <div>
            <dt>{outlineWords.ifNoAnswer(t)}</dt>
            <dd>
              <q>{ask.fallback}</q>
            </dd>
          </div>
        )}
        <div>
          <dt>{outlineWords.where(t)}</dt>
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
  const t = useTranslations();
  const formats = useFormats();
  const [notYet, setNotYet] = useState(false);
  const [restore, setRestore] = useState<QuestionPick>();
  const { request, requestHref } = ask;
  // The panel shows the next request where the decided one stood.
  const tooSoon = usePressHold(request.id);
  const question = request.kind === "Question";
  const subject =
    question &&
    questionBinding(
      view.scene.decisionScope.organizationId,
      view.scene.decisionScope.spaceId,
      view.scene.decisionScope.goalId,
      {
        id: request.recordId ?? request.id,
        version: request.submittedVersion,
        wording: request.question,
        options: request.options,
      },
    );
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
    request.recordId ?? request.id,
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
  const [refusal, setRefusal] = useState<string>();
  if (requestHref) {
    return frame(
      ask.title,
      requestKindLabel(t, request.kind),
      ask.waitsOn && (
        <PersonLine
          name={ask.waitsOn}
          words={(person) =>
            t.rich("web.goalOutlines.request.waitingFor", {
              person: () => person,
              age: isolateText(ask.age),
            })
          }
        />
      ),
      <OpenRequestLink href={requestHref} view={view} />,
    );
  }
  const confirmPayment =
    request.kind === "Approval" && Boolean(request.askBefore);
  const title = confirmation
    ? t("web.goalOutlines.request.confirmation")
    : confirmPayment
      ? t("web.goalOutlines.request.confirmPayment")
      : question
        ? outlineWords.titleQuoted(t, { title: isolateText(request.question) })
        : ask.title;
  const detail = (
    <>
      {receipt && view.phone && <AnswerReceipt view={view} ask={ask} />}
      {confirmPayment && (
        <p className={css.paragraph}>
          <q>{ask.title}</q>
        </p>
      )}
      {request.kind === "Approval" && <ApprovalTarget view={view} ask={ask} />}
      {providing && (
        <section className={css.target} data-flat>
          <strong>{request.target.title}</strong>
          {providedEffect && <p className={css.paragraph}>{providedEffect}</p>}
        </section>
      )}
      {preview && (
        <section
          className={css.confirmation}
          aria-label={t("web.goalOutlines.request.checksEvidence")}
        >
          <ul className={css.evidenceList}>
            {preview.checks.map((check) => (
              <ProofCheck
                key={check.key}
                check={check}
                words={confirmationProofWords(t)}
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
            <section aria-label={t("web.goalOutlines.request.reportedSpend")}>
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
            phone={view.phone}
            navigation={view.navigation}
            spaceId={view.scene.spaceId}
          />
        ) : (
          <ResultTarget ask={ask} result={result} />
        ))}
      {question && <QuestionDetails ask={ask} view={view} />}
      <OutcomeLine
        outcome={
          refusal === decisionKey
            ? { kind: "refused", message: outlineWords.declineRefused(t) }
            : undefined
        }
      />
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
        <PersonLine
          name={ask.waitsOn ?? view.scene.owner ?? view.scene.reader}
          words={(person) =>
            t.rich("web.goalOutlines.record.decides", { person: () => person })
          }
        />
      )}
    </>
  );

  const payment =
    request.kind === "Approval" ? paymentDetails(request) : undefined;
  const decision = (
    <DecisionActions
      key={decisionKey}
      request={request}
      navigation={view.navigation}
      phone={view.phone}
      presentation={compactFoot ? "compact-record" : "record"}
      confirmationWords={
        confirmation ? confirmationWords(t, ask.who) : undefined
      }
      handoffLabel={outlineWords.continueToApproval(t)}
      paymentWords={
        request.kind === "Approval"
          ? {
              approve: payment
                ? t(
                    "web.goalOutlines.request.approvePayment",
                    paymentValues(payment),
                  )
                : t("web.goalOutlines.request.approve"),
              decline: t("web.goalOutlines.request.decline"),
              reason: {
                label: t("web.goalOutlines.request.declineReason"),
                variant: "optional",
                options: [],
                placeholder: t("web.goalOutlines.request.goesBackTo", {
                  agent: isolateText(request.asker),
                }),
                submit: t("web.goalOutlines.request.submitDecline", {
                  kind: request.amount ? "payment" : "approval",
                }),
                cancelLabel: t("web.goalOutlines.record.cancel"),
              },
            }
          : undefined
      }
      provideWords={{
        field: t("web.goalOutlines.request.textOrLink"),
        send: t("web.goalOutlines.request.sendTo", {
          agent: isolateText(request.asker),
        }),
      }}
      stacked={!compactFoot || Boolean(request.stepUpHref)}
      onConfirmGoal={() => {
        if (
          !canConfirm ||
          !revision ||
          !request.recordId ||
          attempted.current === decisionKey
        )
          return;
        attempted.current = decisionKey;
        view.onStepUpDecision({
          requestId: request.id,
          goalBinding: {
            spaceId: view.scene.decisionScope.spaceId,
            goalId: view.scene.decisionScope.goalId,
            requestId: request.recordId,
          },
          channel: "on the web",
          action: "confirm",
          version: revision,
          passes: [],
        });
      }}
      decide={(verb, answer, _pointer, details) => {
        view.decide(ask, {
          verb,
          answer,
          reason: details?.reason,
          details:
            confirmation && revision !== undefined
              ? { ...details, version: revision }
              : details,
        });
      }}
    />
  );
  const actions = receipt ? (
    view.phone ? undefined : (
      <AnswerReceipt view={view} ask={ask} />
    )
  ) : held ? (
    <HeldAnswer
      view={view}
      ask={ask}
      onUndo={(label) => {
        setRestore(label);
        view.undo(label);
      }}
    />
  ) : !canDecide ? undefined : question && handoff ? (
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
          handoffLabel={outlineWords.continueToApproval(t)}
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
        compact={compactFoot}
        actionSize="page-action"
        actionDensity={view.phone ? undefined : "compact"}
        stickyFooter={compactFoot}
        overlayReasons
        acceptLabel={outlineWords.acceptVersion(t, {
          version: formats.number(full.task.result.version),
        })}
        key={decisionKey}
        editorKeys={{ changes: decisionKey, decline: decisionKey }}
        canAccept={permitsResult("accept_task")}
        canRequestChanges={permitsResult("return_task")}
        canDecline={permitsResult("decline_task")}
        onDecide={(decision, reason, pointer, details) => {
          if (tooSoon(pointer)) return;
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
            setRefusal(decisionKey);
            return;
          }
          attempted.current = decisionKey;

          const verb = {
            accepted: "Accepted",
            changes: "Changes requested",
            declined: "Declined",
          }[decision];
          const answer = request.result?.name ?? request.target.title;
          setRefusal(undefined);
          view.decide(ask, {
            verb,
            answer,
            operation: operation[decision],
            reason: decision === "declined" ? undefined : reason,
            details: {
              ...(decline ?? details),
              version: full.task.result.version,
            },
          });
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
        handoffLabel={outlineWords.continueToApproval(t)}
        decide={() => {}}
      />
    )
  ) : handoff ? (
    decision
  ) : confirmation && notYet ? (
    <ReasonForm
      key={decisionKey}
      form={confirmationWords(t, ask.who).reason}
      phone={view.phone}
      actionSize="page-action"
      actionDensity={view.phone ? undefined : "compact"}
      stacked={view.phone && !compactFoot}
      stickyFooter={compactFoot}
      compact={compactFoot}
      overlay
      send={(reason) => {
        if (reason)
          view.decide(ask, {
            verb: "Not yet",
            answer: reason,
            reason,
            operation: "not_yet_goal",
            details: revision === undefined ? undefined : { version: revision },
          });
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
          ? t("web.goalOutlines.request.checkUnavailable")
          : claims.length > 0
            ? t("web.goalOutlines.request.checkOnPage", {
                count: claims.length,
              })
            : t("web.goalOutlines.request.ownerApproval")}
      </p>
      <Button
        variant="primary"
        size="page-action"
        density={view.phone ? undefined : "compact"}
        disabled
      >
        {t("web.goalOutlines.request.confirmAchieved")}
      </Button>
      <Button
        size="page-action"
        density={view.phone ? undefined : "compact"}
        onClick={() => {
          setNotYet(true);
        }}
      >
        {t("web.goalOutlines.request.notYet")}
      </Button>
    </div>
  ) : request.kind === "Approval" && !view.phone ? (
    <div data-payment-verdicts="">{decision}</div>
  ) : (
    decision
  );
  return frame(
    title,
    <PersonLine
      name={ask.who}
      words={(person) =>
        t.rich("web.goalOutlines.request.askContext", {
          person: () => person,
          verb:
            ask.verb === "asks to pay"
              ? "payment"
              : ask.verb === "reports done"
                ? "done"
                : (ask.verb ?? "none"),
          timed: ask.age ? "yes" : "no",
          age: ask.age,
        })
      }
    />,
    detail,
    actions && (
      <>
        {actions}
        {canDecide && !held && ask.chat && (
          <div className={css.closing}>
            <WaitingHint>
              {ask.chat === "asking-agent"
                ? t.rich("web.goalOutlines.request.askingAgentChat", {
                    agent: request.asker,
                    name: (text) => <bdi>{text}</bdi>,
                  })
                : t("web.goalOutlines.request.ownAgentChat")}
            </WaitingHint>
          </div>
        )}
      </>
    ),
  );
}
