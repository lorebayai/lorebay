"use client";

import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import { RecordList } from "@lorebay/ui/goal-live-road";
import { CopyButton } from "@lorebay/ui/copy-button";
import { Button } from "@lorebay/ui/button";
import { RecordPanel, TaskBody } from "@lorebay/ui/goal-live-road";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { useActorDirectory } from "./actors";
import { ChapterRecords } from "./chapter-panel";
import { History, Notes } from "./history-panel";
import { PlanRecords } from "./plan-panel";
import {
  CheckDetails,
  CheckRows,
  RecordBody,
  StepBody,
  SuggestionEditor,
} from "./record-panel";
import { checkOf, count, findThing } from "./records";
import { PersonLine, RequestPanel } from "./request-panel";
import { TaskLinks } from "./task-panel";
import { WaitingRequestRow, Work } from "./work-panel";
import { useMedia, type LiveView, type Open } from "./view-model";
import type { OpenGoalPanel, OpenGoalSuggest } from "./goal-outline-menus";
import css from "./panel-content.module.css";

function StandingSheetBody({
  addressKey,
  title,
  children,
}: {
  addressKey: string;
  title: string;
  children: ReactNode;
}) {
  const body = useRef<HTMLElement>(null);
  const previous = useRef(addressKey);
  useLayoutEffect(() => {
    if (previous.current !== addressKey) {
      previous.current = addressKey;
      body.current?.focus();
    }
  }, [addressKey]);
  return (
    <section ref={body} tabIndex={-1} aria-label={`${title} details`}>
      {children}
    </section>
  );
}

export function Opened({
  view,
  target,
  close,
  open,
  onSuggest,
  returnFocus,
  lifecycle,
}: {
  view: LiveView;
  target: Open;
  close: () => void;
  open: OpenGoalPanel;
  onSuggest?: OpenGoalSuggest;
  returnFocus: () => HTMLElement | null;
  lifecycle?: OverlayLifecycle;
}) {
  const stopPrompt = useRef<HTMLQuoteElement>(null);
  const openAsk = target.kind === "request" ? view.openRequest : undefined;
  const request = openAsk?.request;
  const { scene } = view;
  const backToLive = view.standing && (
    <Button size="page-action" variant="secondary" onClick={close}>
      Back to live view
    </Button>
  );
  const actorByName = useActorDirectory();
  const pursuer = actorByName(scene.agent);
  const shortViewport = useMedia("(height < 480px)");
  const compactRequest =
    view.phone &&
    shortViewport &&
    (request?.kind === "Question" ||
      request?.kind === "Approval" ||
      request?.goalAction === "confirm" ||
      (request?.kind === "Review" && Boolean(request.result)));

  function frame(
    title: string,
    context: ReactNode,
    body: ReactNode,
    foot?: ReactNode,
  ) {
    const addressKey = target.kind + ("id" in target ? target.id : "");
    return (
      <RecordPanel
        title={title}
        context={context}
        foot={foot}
        phone={view.phone}
        enlargedText={view.largeText}
        overlay={!view.phone}
        compactBody={request?.kind === "Question"}
        compactRequest={compactRequest}
        addressKey={addressKey}
        returnFocus={returnFocus}
        close={close}
        {...lifecycle}
      >
        {view.standing && view.phone ? (
          <StandingSheetBody addressKey={addressKey} title={title}>
            {body}
          </StandingSheetBody>
        ) : (
          body
        )}
      </RecordPanel>
    );
  }

  if (target.kind === "request") {
    return openAsk ? (
      <RequestPanel
        key={openAsk.id}
        view={view}
        ask={openAsk}
        frame={frame}
        compactFoot={compactRequest}
      />
    ) : null;
  }

  if (target.kind === "plan")
    return frame("Plan", scene.goal, <PlanRecords view={view} open={open} />);
  if (target.kind === "history")
    return frame(
      "History",
      view.standing ? undefined : scene.goal,
      <History
        view={view}
        open={open}
        earlierPeriods={view.standing?.earlierPeriods}
      />,
      backToLive,
    );
  if (target.kind === "work")
    return frame(
      "Work",
      scene.goal,
      <Work view={view} open={open} onSuggest={onSuggest} />,
    );
  if (target.kind === "checks")
    return frame(
      "Finish",
      scene.ended ?? `Due ${scene.due}`,
      <CheckRows view={view} open={open} />,
    );
  if (target.kind === "stop") {
    const own = view.stopAuthority === "direct";
    const tools: Record<string, string> = {
      codex: "Codex",
      cursor: "Cursor",
      "claude-app": "Claude",
      "claude-code": "Claude Code",
      chatgpt: "ChatGPT",
    };
    const tool = tools[pursuer.harness ?? ""] ?? "the agent’s tool";
    const prompt = `Stop work on ${scene.goal} after your current action. Report what is finished and what remains.`;
    return frame(
      `How to stop ${scene.agent}`,
      <PersonLine name={scene.sponsor} />,
      <>
        <p className={css.paragraph}>
          Each agent’s own tool enforces its limits.
        </p>
        {own ? (
          <>
            <p className={css.paragraph}>
              Stopping happens in {scene.agent}’s own chat, in {tool}.
            </p>
            <blockquote ref={stopPrompt}>{prompt}</blockquote>
          </>
        ) : (
          <p className={css.paragraph}>
            {scene.sponsor} stops {scene.agent} in its own chat, in {tool}.
          </p>
        )}
      </>,
      view.stopAuthority &&
        (own ? (
          <CopyButton
            size="page-action"
            text={prompt}
            label="Copy stop prompt"
            selectionRef={stopPrompt}
          />
        ) : (
          scene.stopHref && (
            <Button
              size="page-action"
              onClick={() => {
                if (scene.stopHref) view.navigate(scene.stopHref);
              }}
            >
              Ask {scene.sponsor} to stop
            </Button>
          )
        )),
    );
  }

  if (!("id" in target)) return null;
  if (target.kind === "chapter" || target.kind === "notes") {
    const chapter = scene.chapters.find(({ id }) => id === target.id);
    if (!chapter) return null;
    if (target.kind === "notes")
      return frame(
        count(chapter.notes, "note"),
        chapter.name,
        <Notes chapter={chapter} view={view} />,
      );
    if (view.standing)
      return frame(
        chapter.dates.split(" · ", 1)[0] ?? chapter.dates,
        chapter.dates,
        <ChapterRecords
          chapter={chapter}
          view={view}
          open={open}
          periodPanel
          onSuggest={onSuggest}
        />,
        backToLive,
      );
    const who = chapter.by ?? scene.agent;
    return frame(
      chapter.name,
      <PersonLine name={who}>{` · ${chapter.dates}`}</PersonLine>,
      <ChapterRecords
        chapter={chapter}
        view={view}
        open={open}
        onSuggest={onSuggest}
      />,
    );
  }

  if (target.kind === "check") {
    const check = checkOf(scene, target.id);
    return check
      ? frame(
          check.name,
          "Finish check",
          <CheckDetails check={check} view={view} open={open} />,
        )
      : null;
  }
  if (target.kind === "step") {
    const step = scene.steps.find(({ id }) => id === target.id);
    return step
      ? frame(
          step.title,
          [
            step.proposed ? "Proposed" : "Next in the plan",
            step.revision && step.revision > 1
              ? `revision ${String(step.revision)}`
              : undefined,
          ]
            .filter(Boolean)
            .join(" · "),
          <StepBody step={step} view={view} open={open} />,
        )
      : null;
  }

  const thing = findThing(scene, target.id);
  if (!thing) return null;
  const context = thing.who ? (
    <PersonLine name={thing.who}>
      {thing.date && ` · ${thing.date}`}
      {target.kind === "task" && thing.revision && thing.revision > 1
        ? ` · revision ${String(thing.revision)}`
        : undefined}
    </PersonLine>
  ) : undefined;
  if (target.kind === "record")
    return frame(
      thing.title,
      context,
      <RecordBody thing={thing} view={view} open={open} />,
    );

  const ask = view.askFor(thing.id);
  const other = scene.otherAsks?.find(({ about }) => about.includes(thing.id));
  return frame(
    thing.title,
    context,
    <>
      <TaskBody thing={thing} actor={actorByName(thing.who ?? scene.agent)} />
      {other && (
        <RecordList>
          <WaitingRequestRow ask={other} view={view} open={open} />
        </RecordList>
      )}
      <RecordBody thing={thing} view={view} open={open} summary={false} />
      <SuggestionEditor
        key={thing.id}
        view={view}
        id={thing.id}
        anchor={thing.title}
        revision={thing.revision ?? 1}
        who={thing.who ?? scene.agent}
        open={open}
      />
    </>,
    <>
      {ask && (
        <Button
          variant="primary"
          size="page-action"
          onClick={() => {
            open({ kind: "request", id: ask.id });
          }}
        >
          {ask.act}
        </Button>
      )}
      <TaskLinks thing={thing} view={view} open={open} />
    </>,
  );
}
