import { longAge } from "../tasks-list/task-appearance";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { Dock } from "@lorebay/ui/dock";
import { TaskLink as Link } from "./frame";
import { Agent } from "@lorebay/ui/space-list";
import {
  WaitingCard,
  WaitingNotice,
  type DecisionReceipt,
  type WaitingAction,
} from "@lorebay/ui/waiting-card";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Controls } from "./decision";
import { AskForReview, AskSponsorDialog } from "./decision-dialogs";
import { Mark, Name, useTaskActor } from "./frame";
import { isUnrequestedDelivery } from "./model";
import { QuestionDetails } from "./request-details";
import { Facts } from "./task-facts";
import type { SponsorQuestionTopic, TaskView } from "./use-task";
import css from "./page.module.css";

export function AskSponsor({
  view,
  topic,
  label,
}: {
  view: TaskView;
  topic: SponsorQuestionTopic;
  label: string;
}) {
  const [open, setOpen] = useState(false);
  const [sent, setSent] = useState(false);
  const retry = topic === "retry";
  const sponsor = view.scene.sponsor.split(" ")[0] ?? view.scene.sponsor;
  const message = `Question sent to ${view.scene.sponsor}`;
  const showQuestion = () => {
    setOpen(true);
  };
  const action = sent ? (
    <small role="status">{message}</small>
  ) : (
    <Button
      size={view.buttonSize}
      variant={retry ? "primary" : "ghost"}
      onClick={showQuestion}
    >
      {label}…
    </Button>
  );
  return (
    <>
      {retry && view.phone ? (
        <Dock
          className={css.retryDock}
          receipt={sent ? { text: message } : undefined}
          action={
            sent
              ? undefined
              : {
                  id: "ask-to-retry",
                  title: label,
                  actor: <Mark name={view.scene.agent} size="md" />,
                  short:
                    view.content.failed?.retrySummary ??
                    view.content.failed?.needs ??
                    view.scene.title,
                  subtitle: `${sponsor} can retry it`,
                  openLabel: `Ask ${sponsor}…`,
                  openDirect: showQuestion,
                  actions: null,
                }
          }
        />
      ) : retry ? (
        <WaitingNotice heading="Retry">{action}</WaitingNotice>
      ) : (
        action
      )}
      {open && (
        <AskSponsorDialog
          phone={view.phone}
          sponsor={view.scene.sponsor}
          subject={label}
          onClose={() => {
            setOpen(false);
          }}
          onSend={(words) => {
            view.askSponsor(topic, words);
            setOpen(false);
            setSent(true);
          }}
        />
      )}
    </>
  );
}

export function DeliveredActs({ view }: { view: TaskView }) {
  const canRequestReview = view.canRequestReview && view.reviewers.length > 0;
  if (
    view.stale ||
    view.version !== view.latestVersion ||
    !isUnrequestedDelivery(view.scene) ||
    (!view.canAccept && !canRequestReview) ||
    view.verdict ||
    view.reviewer
  )
    return null;
  return (
    <WaitingNotice heading="No review asked">
      {!view.canAccept && view.canDecideResult && view.acceptanceAuthority && (
        <p>{view.acceptanceAuthority}</p>
      )}
      <div className={css.acts} data-phone={view.phone || undefined}>
        {view.canAccept && (
          <Button
            size={view.buttonSize}
            data-delivered-accept=""
            onClick={() => {
              view.showVerdictDialog("accepted");
            }}
          >
            {view.nameVerdictVersion && view.version > 0
              ? `Accept version ${String(view.version)}`
              : "Accept result"}
          </Button>
        )}
        {canRequestReview && (
          <AskForReview
            phone={view.phone}
            reviewers={view.reviewers}
            onSelect={view.askForReview}
            initialOpen={view.mode === "reviewers"}
          />
        )}
      </div>
    </WaitingNotice>
  );
}

export function AcceptanceAuthorityNotice({ view }: { view: TaskView }) {
  const canRequestReview = view.canRequestReview && view.reviewers.length > 0;
  const deliveredShown =
    !view.stale &&
    view.version === view.latestVersion &&
    isUnrequestedDelivery(view.scene) &&
    (view.canAccept || canRequestReview) &&
    !view.verdict &&
    !view.reviewer;
  if (
    view.historyRequest ||
    view.stale ||
    !view.canDecideResult ||
    view.canAccept ||
    !view.acceptanceAuthority ||
    view.scene.word === "Accepted" ||
    view.verdict === "accepted" ||
    view.decisionAsk?.kind === "verdict" ||
    deliveredShown
  )
    return null;
  return (
    <WaitingNotice heading="Accepting this result">
      <p>{view.acceptanceAuthority}</p>
    </WaitingNotice>
  );
}

export function NoReviewerCard({ view }: { view: TaskView }) {
  if (!view.scene.noReviewerReason) return null;
  return (
    <WaitingNotice heading="No reviewer yet">
      <p>{view.scene.noReviewerReason}</p>
    </WaitingNotice>
  );
}

export function decisionReceipt(view: TaskView): DecisionReceipt | undefined {
  return view.receipt
    ? {
        text: view.receipt,
        onUndo: view.undoable ? view.undo : undefined,
      }
    : undefined;
}

export function readOnlyRequest(view: TaskView): WaitingAction | undefined {
  const { ask, viewer } = view.scene;
  if (
    view.historyRequest ||
    (ask?.kind !== "answer" && ask?.kind !== "verdict")
  )
    return undefined;
  const first = ask.answerer?.split(" ")[0];
  const question = ask.kind === "answer";
  const elsewhere =
    question && Boolean(ask.answerer && ask.answerer !== viewer);
  const unavailableReason = view.embedded && view.unavailableReason;
  const age = longAge(ask.age) ?? ask.age;
  const compactOtherParty = view.embedded && elsewhere && !unavailableReason;
  const options = ask.options?.length ? (
    <ul
      className={css.readOnlyOptions}
      data-compact={compactOtherParty || undefined}
    >
      {ask.options.map(({ id, label, recommended }) => (
        <li key={id}>
          {label}
          {recommended && ` · ${ask.who} recommends`}
        </li>
      ))}
    </ul>
  ) : null;
  return {
    id: ask.id,
    actor: compactOtherParty ? (
      <RecordWaitingMark name={ask.who} />
    ) : (
      <Mark name={ask.who} size="md" />
    ),
    lead: (
      <>
        {compactOtherParty ? (
          (ask.name ?? ask.who)
        ) : (
          <Name name={ask.who} label={ask.name} />
        )}{" "}
        {ask.verb}
        {!unavailableReason && age && (
          <small className={css.actionOrigin}>{age} ago</small>
        )}
      </>
    ),
    heading:
      ask.answerer === viewer
        ? "Waiting on you"
        : first
          ? `Waiting on ${first}${elsewhere ? ` · ${first} answers here` : ""}`
          : "Waiting for a decision",
    title: ask.title,
    short: ask.short,
    openLabel: ask.act,
    actions: compactOtherParty ? options : null,
    hint: compactOtherParty ? ask.meanwhile : undefined,
    detail: unavailableReason ? (
      <>
        {age && <span>Asked {age} ago</span>}
        {view.availability === "read-only" ? (
          <CapabilityLine cause="read-only">{unavailableReason}</CapabilityLine>
        ) : (
          <p className={css.readOnlyMeanwhile}>{unavailableReason}</p>
        )}
      </>
    ) : !compactOtherParty ? (
      <>
        {options}
        {ask.meanwhile && (
          <p className={css.readOnlyMeanwhile}>{ask.meanwhile}</p>
        )}
      </>
    ) : undefined,
  };
}

function RecordWaitingMark({ name }: { name: string }) {
  const actor = useTaskActor(name);
  return actor?.harness ? (
    <span aria-hidden="true">
      <Agent name={name} harness={actor.harness} tint={actor.tint} />
    </span>
  ) : (
    <Mark name={name} size="md" />
  );
}

export function currentAction(view: TaskView): WaitingAction | undefined {
  if (view.historyRequest) return undefined;
  const ask = view.decisionAsk;
  const prompt = view.phone ? view.quietPrompt : undefined;
  if (prompt)
    return {
      id: "quiet-prompt",
      title: view.scene.title,
      short: view.scene.agent,
      actor: <Mark name={view.scene.agent} size="md" />,
      subtitle: "Continue in chat",
      openLabel: `Copy a prompt for ${view.scene.agent}`,
      copyText: prompt,
      actions: null,
    };
  if (!ask) return undefined;
  const meanwhile =
    view.embedded && ask.kind === "answer" ? ask.meanwhile : undefined;
  const chatHint =
    !view.answerRecord && view.mode === "ask" ? ask.chatHint : undefined;
  const age = view.embedded ? (longAge(ask.age) ?? ask.age) : ask.age;
  const waitingOnReviewer =
    ask.kind === "verdict" && view.embedded
      ? (view.waitingOnReviewer ??
        (!view.canAnswer && ask.answerer
          ? `Waiting on ${ask.answerer.split(" ")[0] ?? ask.answerer} · You can also decide`
          : undefined))
      : ask.kind === "verdict" && (!view.canAccept || !view.canAnswer)
        ? (view.waitingOnReviewer ??
          (!view.canAnswer ? "Waiting for reviewer" : undefined))
        : undefined;
  return {
    id: ask.id,
    actor: view.embedded ? (
      <RecordWaitingMark name={ask.who} />
    ) : (
      <Mark name={ask.who} size="md" />
    ),
    lead: (
      <>
        {view.embedded ? (
          (ask.name ?? ask.who)
        ) : (
          <Name name={ask.who} label={ask.name} />
        )}{" "}
        {ask.verb}
        <small className={css.actionOrigin}>
          {ask.from ? <Link href={ask.from.href}>{ask.from.title}</Link> : null}
          {ask.from && ask.age ? ", " : ""}
          {age && `${age} ago`}
        </small>
      </>
    ),
    title:
      ask.kind === "verdict" && view.embedded && view.mode === "changes" ? (
        "What should change?"
      ) : ask.kind === "verdict" && view.embedded && view.mode === "decline" ? (
        "Decline this result?"
      ) : ask.kind === "answer" && !view.embedded ? (
        <QuestionDetails ask={ask} answer={view.answerRecord?.words}>
          <q>{ask.title}</q>
        </QuestionDetails>
      ) : ask.kind === "approval" ? (
        <q>{ask.title}</q>
      ) : (
        ask.title
      ),
    settled: Boolean(view.answerRecord && !view.undoable),
    heading:
      view.answerRecord && !view.undoable
        ? ask.kind === "approval"
          ? "Decision recorded"
          : "Answered"
        : waitingOnReviewer,
    short: ask.short,
    hint:
      meanwhile && chatHint ? (
        <>
          {meanwhile}
          <br />
          {chatHint}
        </>
      ) : (
        (meanwhile ?? chatHint)
      ),
    openLabel:
      view.answerRecord?.due !== undefined
        ? "Undo or view answer"
        : view.answerRecord
          ? "View decision"
          : ask.act,
    subtitle:
      view.answerRecord && !view.undoable
        ? ask.kind === "approval"
          ? "Decision recorded"
          : "Answered"
        : waitingOnReviewer,
    actions: (
      <Controls
        view={view}
        ask={ask}
        onLeave={() => {
          view.openDecision(false);
        }}
      />
    ),
  };
}

export function Side({
  view,
  action,
  receipt,
  retry,
}: {
  view: TaskView;
  action?: WaitingAction;
  receipt?: DecisionReceipt;
  retry?: ReactNode;
}) {
  const rail = useRef<HTMLDivElement>(null);
  const height = useRef(0);
  useLayoutEffect(() => {
    if (!rail.current) return;
    if (view.decidedNow && height.current) {
      rail.current.style.minBlockSize = `${String(height.current)}px`;
    } else if (!view.verdict) {
      const element = rail.current;
      element.style.minBlockSize = "";
      const measure = () => {
        if (view.mode === "ask" && !view.stale)
          height.current = element.getBoundingClientRect().height;
      };
      measure();
      const observer = new ResizeObserver(measure);
      observer.observe(element);
      return () => {
        observer.disconnect();
      };
    }
  }, [view.verdict, view.decidedNow, view.mode, view.stale, view.tight]);

  if (view.historyRequest) return null;
  return (
    <aside className={css.side} aria-label="Task facts and decisions">
      {!view.tight && (action || receipt) && (
        <div className={css.decisionSlot} ref={rail}>
          <WaitingCard
            action={action}
            receipt={receipt}
            animate={view.animateVerdict}
          />
        </div>
      )}
      {retry}
      <NoReviewerCard view={view} />
      <DeliveredActs view={view} />
      <AcceptanceAuthorityNotice view={view} />
      <Facts view={view} />
    </aside>
  );
}
