"use client";

import { questionBindingKey } from "../../tasks/task-page/model";
import { viewStateKey } from "../../../../shell/route-navigation";

import { Button } from "@lorebay/ui/button";
import { useLayoutEffect, useRef, useState } from "react";
import { InlineDecision } from "../../requests/waiting-on-you/inline-decision";
import type { Request } from "../../requests/request";
import {
  taskQuestionBinding,
  type TaskLiveQuestion,
  type TaskLiveScene,
} from "./model";
import type { TaskPanelContext } from "./panel-context";
import { PageLink, PanelFrame } from "./panel-frame";
import { PersonLine } from "../goal-live-view/request-panel";
import css from "./task-panel.module.css";

function targetOf(scene: TaskLiveScene): Request["target"] {
  return {
    section: "tasks",
    spaceId: scene.spaceId,
    href: scene.href,
    title: scene.title,
    objectKey: scene.key,
  };
}

export function QuestionPanel(props: {
  view: TaskPanelContext;
  question: TaskLiveQuestion;
}) {
  const subject = taskQuestionBinding(props.view.namespace, props.question);
  return (
    <ScopedQuestion
      key={subject ? questionBindingKey(subject) : props.question.id}
      {...props}
    />
  );
}

function ScopedQuestion({
  view,
  question,
}: {
  view: TaskPanelContext;
  question: TaskLiveQuestion;
}) {
  const answer = view.answers[question.id];
  const subject = taskQuestionBinding(view.namespace, question);
  const own = question.answererId
    ? question.answererId === view.readerId
    : question.answerer === view.scene.viewer;
  const canAnswer = view.canAnswer(question.id);
  const options = useRef<HTMLDivElement>(null);
  const receipt = useRef<HTMLDivElement>(null);
  const undo = useRef<HTMLButtonElement>(null);
  const [restore, setRestore] = useState<string>();
  const lastStatus = useRef(answer?.status);
  useLayoutEffect(() => {
    if (lastStatus.current === answer?.status) return;
    lastStatus.current = answer?.status;
    if (answer?.status === "held") undo.current?.focus({ preventScroll: true });
    else if (answer?.status === "recorded")
      receipt.current?.focus({ preventScroll: true });
    else if (restore) {
      const id = restore;
      options.current
        ?.querySelector<HTMLElement>(`[data-answer-option="${CSS.escape(id)}"]`)
        ?.focus({ preventScroll: true });
    }
  }, [answer?.status, question.options, restore]);

  const request: Request = {
    id: question.id,
    submittedVersion: question.version,
    kind: "Question",
    asker: question.asker,
    askerHarness: question.askerHarness,
    age: question.age,
    minutes: 0,
    question: question.title,
    target: targetOf(view.scene),
    options: question.options,
  };
  const actions =
    canAnswer && subject && answer?.optionId && answer.status === "held" ? (
      <div className={css.hold}>
        <strong role="status">Answered {answer.text}</strong>
        <div>
          <span>Records in {answer.remainingSeconds ?? 10}&nbsp;s</span>
          <Button
            size="page-action"
            density="compact"
            variant="ghost"
            ref={undo}
            onClick={() => {
              if (!answer.optionId) return;
              setRestore(answer.optionId);
              view.onUndo({ subject, optionId: answer.optionId });
            }}
          >
            Undo
          </Button>
        </div>
      </div>
    ) : canAnswer && subject && !answer ? (
      <div ref={options}>
        <InlineDecision
          request={request}
          navigation={view.navigation}
          phone={view.phone}
          shortcuts={view.shortcuts && !view.phone}
          askerTint={view.actor(question.asker).tint}
          holdKeyboardPicks
          answerLayout={view.phone ? "phone" : undefined}
          chatHint={question.chatHint}
          key={viewStateKey(
            view.taskId,
            question.id,
            question.title,
            ...question.options.map(({ id, label, recommended }) =>
              viewStateKey(id, label, recommended),
            ),
            canAnswer,
          )}
          onDecision={(_verb, text, _pointer, details) => {
            view.onAnswer(subject, text, details?.pickedOptionId);
          }}
        />
      </div>
    ) : undefined;
  const answerer = view.actor(question.answerer);

  return (
    <PanelFrame
      view={view}
      title={`“${question.title}”`}
      context={
        <PersonLine
          name={question.asker}
          actor={view.actor(question.asker, question.askerHarness)}
        >
          {" "}
          asks · <bdi>{question.age}</bdi>
        </PersonLine>
      }
      actions={actions}
    >
      {answer?.status === "recorded" ? (
        <div className={css.receipt} ref={receipt} role="status" tabIndex={-1}>
          <PersonLine name={answerer.name} actor={answerer}>
            {" "}
            answered
          </PersonLine>
          <strong dir="auto">{answer.text}</strong>
          <span>
            {answer.channel ?? "on the web"} · <bdi>{answer.when}</bdi>
          </span>
        </div>
      ) : (
        <div className={own ? undefined : css.otherAnswerer}>
          <PersonLine name={answerer.name} actor={answerer}>
            {own
              ? answer?.status === "held"
                ? ""
                : canAnswer
                  ? " · Waiting on you"
                  : " · Answering is on hold"
              : ` answers here${question.chat ? " or in their own chat" : ""}.`}
          </PersonLine>
        </div>
      )}
      <dl className={css.facts}>
        <div>
          <dt>Why</dt>
          <dd>
            <q>{question.why}</q>
          </dd>
        </div>
        <div>
          <dt>Meanwhile</dt>
          <dd>
            <q>{question.meanwhile}</q>
          </dd>
        </div>
        {question.fallback && (
          <div>
            <dt>If no answer</dt>
            <dd>
              <q>{question.fallback}</q>
            </dd>
          </div>
        )}
        <div>
          <dt>Where</dt>
          <dd>
            <PageLink href={view.scene.href} navigate={view.onNavigate}>
              <span className={css.factLink}>{view.scene.title}</span>
            </PageLink>
          </dd>
        </div>
      </dl>
    </PanelFrame>
  );
}
