"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { questionBindingKey } from "../../tasks/task-page/model";
import { viewStateKey } from "../../../../shell/route-navigation";

import { Button } from "@lorebay/ui/button";
import { useLayoutEffect, useRef, useState } from "react";
import { InlineDecision } from "../../requests/waiting-on-you/inline-decision";
import type { Request } from "../../requests/request";
import {
  isolateText,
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
  const t = useTranslations();
  const format = useFormats();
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
    age: question.age,
    minutes: 0,
    question: question.title,
    target: targetOf(view.scene),
    options: question.options,
  };
  const actions =
    canAnswer && subject && answer?.optionId && answer.status === "held" ? (
      <div className={css.hold}>
        <strong role="status">
          {t("web.outlines.task.answered", {
            text: isolateText(answer.text),
          })}
        </strong>
        <div>
          <span>
            {t("web.outlines.question.recordsIn", {
              seconds: format.number(answer.remainingSeconds ?? 10),
            })}
          </span>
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
            {t("web.outlines.task.undo")}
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
      title={t("web.outlines.question.titleQuoted", {
        title: isolateText(question.title),
      })}
      context={t.rich("web.outlines.question.asksAge", {
        person: () => (
          <PersonLine
            name={question.asker}
            actor={view.actor(question.asker, question.askerHarness)}
          />
        ),
        age: question.age,
        v: (chunks) => <bdi>{chunks}</bdi>,
      })}
      actions={actions}
    >
      {answer?.status === "recorded" ? (
        <div className={css.receipt} ref={receipt} role="status" tabIndex={-1}>
          <span>
            {t.rich("web.outlines.question.answeredBy", {
              person: () => (
                <PersonLine name={answerer.name} actor={answerer} />
              ),
            })}
          </span>
          <strong dir="auto">{answer.text}</strong>
          <span>
            {t.rich("web.outlines.question.recordedMeta", {
              channel: answer.channel ?? t("web.outlines.task.onWeb"),
              when: answer.when,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        </div>
      ) : (
        <div className={own ? undefined : css.otherAnswerer}>
          {own ? (
            answer?.status === "held" ? (
              <PersonLine name={answerer.name} actor={answerer} />
            ) : (
              t.rich(
                canAnswer
                  ? "web.outlines.question.waitingOnPerson"
                  : "web.outlines.question.onHoldForPerson",
                {
                  person: () => (
                    <PersonLine name={answerer.name} actor={answerer} />
                  ),
                },
              )
            )
          ) : (
            t.rich(
              question.chat
                ? "web.outlines.question.answersHereOrChat"
                : "web.outlines.question.answersHere",
              {
                person: () => (
                  <PersonLine name={answerer.name} actor={answerer} />
                ),
              },
            )
          )}
        </div>
      )}
      <dl className={css.facts}>
        <div>
          <dt>{t("web.outlines.question.why")}</dt>
          <dd>
            <q>{question.why}</q>
          </dd>
        </div>
        <div>
          <dt>{t("web.outlines.question.meanwhile")}</dt>
          <dd>
            <q>{question.meanwhile}</q>
          </dd>
        </div>
        {question.fallback && (
          <div>
            <dt>
              {question.fallbackBy
                ? t("web.outlines.question.ifNoAnswerBy", {
                    when: question.fallbackBy,
                  })
                : t("web.outlines.question.ifNoAnswer")}
            </dt>
            <dd>
              <q>{question.fallback}</q>
            </dd>
          </div>
        )}
        <div>
          <dt>{t("web.outlines.question.where")}</dt>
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
