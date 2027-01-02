"use client";

import { outlineWords } from "../outline-words";
import { isolateText } from "../task-live-view/model";
import { useTranslations } from "#translator";
import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import { RecordList } from "@lorebay/ui/goal-live-road";
import { CopyButton } from "@lorebay/ui/copy-button";
import { Button } from "@lorebay/ui/button";
import {
  allowedRouteHref,
  followRouteLink,
} from "../../../../shell/route-navigation";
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
import { checkOf, findThing } from "./records";
import { requestAction } from "./request-bar";
import {
  OpenRequestLink,
  PersonAttribution,
  PersonLine,
  RequestPanel,
} from "./request-panel";
import { TaskLinks } from "./task-panel";
import { WaitingRequestRow, Work } from "./work-panel";
import {
  useMedia,
  type LiveView,
  type Open,
  type OpenGoalPanel,
} from "./view-model";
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
  const t = useTranslations();
  const body = useRef<HTMLElement>(null);
  const previous = useRef(addressKey);
  useLayoutEffect(() => {
    if (previous.current !== addressKey) {
      previous.current = addressKey;
      body.current?.focus();
    }
  }, [addressKey]);
  return (
    <section
      ref={body}
      tabIndex={-1}
      aria-label={t("web.goalOutlines.panel.details", {
        title: isolateText(title),
      })}
    >
      {children}
    </section>
  );
}

export function Opened({
  view,
  target,
  close,
  open,
  returnFocus,
  lifecycle,
}: {
  view: LiveView;
  target: Open;
  close: () => void;
  open: OpenGoalPanel;
  returnFocus: () => HTMLElement | null;
  lifecycle?: OverlayLifecycle;
}) {
  const t = useTranslations();
  const stopPrompt = useRef<HTMLQuoteElement>(null);
  const openAsk = target.kind === "request" ? view.openRequest : undefined;
  const request = openAsk?.request;
  const { scene } = view;
  const backToLive = view.standing && (
    <Button size="page-action" variant="secondary" onClick={close}>
      {t("web.goalOutlines.panel.backToLive")}
    </Button>
  );
  const { historyHref } = view;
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
    return frame(
      t("web.goalOutlines.plan.title"),
      scene.goal,
      <PlanRecords view={view} open={open} />,
    );
  if (target.kind === "history")
    return frame(
      outlineWords.historyTitle(t),
      view.standing ? undefined : isolateText(scene.goal),
      <History
        view={view}
        open={open}
        earlierPeriods={view.standing?.earlierPeriods}
      />,
      <>
        {backToLive}
        {historyHref && (
          <Button
            size="page-action"
            variant="secondary"
            render={<a href={historyHref} />}
            onClick={(event) => {
              followRouteLink(event, historyHref, view.navigate);
            }}
          >
            {t("web.goalOutlines.history.fullHistory")}
          </Button>
        )}
      </>,
    );
  if (target.kind === "work")
    return frame(
      t("web.goalOutlines.work.title"),
      scene.goal,
      <Work view={view} open={open} />,
    );
  if (target.kind === "checks")
    return frame(
      t("web.goalOutlines.panel.finish"),
      scene.ended ?? t("web.goalOutlines.panel.due", { date: scene.due }),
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
    const tool =
      tools[pursuer.harness ?? ""] ?? t("web.goalOutlines.panel.agentTool");
    const prompt = t("web.goalOutlines.panel.stopPrompt", {
      goal: scene.key ?? scene.id,
    });
    return frame(
      t("web.goalOutlines.panel.stop", { agent: isolateText(scene.agent) }),
      <PersonLine name={scene.sponsor} />,
      <>
        <p className={css.paragraph}>
          {t("web.goalOutlines.panel.toolLimits")}
        </p>
        {own ? (
          <>
            <p className={css.paragraph}>
              {t("web.goalOutlines.panel.stopOwn", {
                agent: isolateText(scene.agent),
                tool,
              })}
            </p>
            <blockquote ref={stopPrompt}>{prompt}</blockquote>
          </>
        ) : (
          <p className={css.paragraph}>
            {t("web.goalOutlines.panel.stopBySponsor", {
              sponsor: isolateText(scene.sponsor),
              agent: isolateText(scene.agent),
              tool,
            })}
          </p>
        )}
      </>,
      view.stopAuthority &&
        (own ? (
          <CopyButton
            size="page-action"
            text={prompt}
            label={t("web.goalOutlines.panel.copyStop")}
            data-testid="goal-copy-stop"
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
              {t("web.goalOutlines.panel.askToStop", {
                sponsor: isolateText(scene.sponsor),
              })}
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
        outlineWords.notes(t, { count: chapter.notes }),
        chapter.name,
        <Notes chapter={chapter} view={view} />,
      );
    if (view.standing)
      return frame(
        chapter.periodNumber === undefined
          ? chapter.dates
          : t("web.goalOutlines.period.week", { number: chapter.periodNumber }),
        chapter.dates,
        <ChapterRecords
          chapter={chapter}
          view={view}
          open={open}
          periodPanel
        />,
        backToLive,
      );
    return frame(
      chapter.name,
      chapter.by ? (
        <PersonAttribution name={chapter.by} date={chapter.dates} agent />
      ) : (
        chapter.dates
      ),
      <ChapterRecords chapter={chapter} view={view} open={open} />,
    );
  }

  if (target.kind === "check") {
    const check = checkOf(scene, target.id);
    return check
      ? frame(
          check.name,
          t("web.goalOutlines.panel.finishCheck"),
          <CheckDetails check={check} view={view} open={open} />,
        )
      : null;
  }
  if (target.kind === "step") {
    const step = scene.steps.find(({ id }) => id === target.id);
    return step
      ? frame(
          step.title,
          t("web.goalOutlines.plan.stepStatus", {
            state: step.proposed ? "proposed" : "next",
            revision: step.revision ?? 1,
          }),
          <StepBody step={step} view={view} open={open} />,
        )
      : null;
  }

  const thing = findThing(scene, target.id);
  if (!thing) return null;
  const context = thing.who ? (
    <PersonAttribution
      name={thing.who}
      date={thing.date}
      agent={thing.byAgent}
      revision={
        target.kind === "task" && (thing.revision ?? 0) > 1
          ? thing.revision
          : undefined
      }
    />
  ) : undefined;
  if (target.kind === "record") {
    const requestHref = allowedRouteHref(
      view.webBase,
      view.navigation,
      thing.href,
      "request",
      { spaceId: scene.spaceId },
    );
    return frame(
      thing.title,
      context,
      <RecordBody thing={thing} view={view} open={open} />,
      requestHref && <OpenRequestLink href={requestHref} view={view} />,
    );
  }

  const ask = view.askFor(thing.id);
  const other = scene.otherAsks?.find(
    ({ id, about }) => id === thing.requestId || about.includes(thing.id),
  );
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
          {requestAction(t, ask.act)}
        </Button>
      )}
      <TaskLinks thing={thing} view={view} open={open} />
    </>,
  );
}
