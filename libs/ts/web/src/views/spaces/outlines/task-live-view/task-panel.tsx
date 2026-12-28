"use client";

import { useTranslations } from "#translator";
import { RecordList, RecordRow } from "@lorebay/ui/goal-live-road";
import { useMemo } from "react";
import { ChapterBody } from "./chapter-body";
import { fileAtVersion, FilePanel, FilesPanel } from "./files-panel";
import { HistoryPanel } from "./history-panel";
import {
  checkpointTally,
  childStatusLabel,
  type TaskLiveChapter,
  type TaskLiveScene,
} from "./model";
import { recordAddress, type TaskPanelContext } from "./panel-context";
import { PageLink, PanelFrame } from "./panel-frame";
import { ProposalPanel } from "./proposal-panel";
import { QuestionPanel } from "./question-panel";
import { SelectedRecordPanel } from "./record-panel";
import { ResultPanel } from "./result-panel";
import { SuggestPanel } from "./suggest-panel";
import { PersonLine } from "../goal-live-view/request-panel";

type PanelProps = Omit<TaskPanelContext, "records" | "latest" | "files">;

function CheckpointPanel({
  view,
  chapter,
}: {
  view: TaskPanelContext;
  chapter: TaskLiveChapter;
}) {
  const t = useTranslations();
  return (
    <PanelFrame
      view={view}
      title={chapter.title}
      context={[chapter.time, checkpointTally(t, chapter)]
        .filter(Boolean)
        .join(" · ")}
    >
      <ChapterBody
        chapter={chapter}
        childrenAtChapter={view.scene.children.filter(
          (child) => child.chapter === chapter.id,
        )}
        actor={view.actor}
        open={view.open}
      />
    </PanelFrame>
  );
}

export function useTaskLiveLookup(scene: TaskLiveScene) {
  const { records, latest } = useMemo(() => {
    const recordMap = new Map<
      string,
      TaskPanelContext["records"] extends ReadonlyMap<string, infer Item>
        ? Item
        : never
    >();
    const latestMap = new Map<
      string,
      TaskPanelContext["latest"] extends ReadonlyMap<string, infer Item>
        ? Item
        : never
    >();
    for (const chapter of scene.chapters) {
      for (const record of chapter.records) {
        const item = { record, chapter };
        recordMap.set(recordAddress(record.id, record.revision), item);
        const previous = latestMap.get(record.id);
        if (!previous || previous.record.revision <= record.revision)
          latestMap.set(record.id, item);
        if (record.testId && record.testId !== record.id) {
          const previousTest = latestMap.get(record.testId);
          if (!previousTest || previousTest.record.revision <= record.revision)
            latestMap.set(record.testId, item);
        }
      }
    }
    return { records: recordMap, latest: latestMap };
  }, [scene.chapters]);
  const files = useMemo(() => {
    const index = new Map(scene.files.map((file) => [file.id, file]));
    for (const file of scene.files)
      if (file.filename && !index.has(file.filename))
        index.set(file.filename, file);
    return index;
  }, [scene.files]);
  return { records, latest, files };
}

export function TaskPanel(props: PanelProps) {
  const t = useTranslations();
  const { scene, target } = props;
  const lookup = useTaskLiveLookup(scene);
  const view = { ...props, ...lookup };
  switch (target.kind) {
    case "request": {
      if (props.requestCard)
        return (
          <PanelFrame
            view={view}
            title={t("web.outlines.panel.request")}
            context={scene.title}
          >
            {props.requestCard.card(target.id)}
          </PanelFrame>
        );
      const question = scene.requests.find(({ id }) => id === target.id);
      return (
        question && (
          <QuestionPanel key={question.id} view={view} question={question} />
        )
      );
    }
    case "files":
      return <FilesPanel view={view} />;
    case "file": {
      const file = lookup.files.get(target.id);
      return (
        file && (
          <FilePanel
            key={file.id}
            view={view}
            file={fileAtVersion(file, target.version)}
          />
        )
      );
    }
    case "result":
      return <ResultPanel view={view} />;
    case "proposal":
      return <ProposalPanel view={view} />;
    case "history":
      return <HistoryPanel view={view} />;
    case "record":
    case "suggest": {
      if (target.kind === "record") {
        const question = scene.requests.find(({ id }) => id === target.id);
        if (question)
          return (
            <QuestionPanel key={question.id} view={view} question={question} />
          );
      }
      const key = recordAddress(target.id, target.revision);
      const item = lookup.records.get(key);
      if (!item) return null;
      return target.kind === "record" ? (
        <SelectedRecordPanel key={key} view={view} record={item.record} />
      ) : (
        <SuggestPanel key={key} view={view} anchor={item.record} />
      );
    }
    case "chapter":
    case "notes": {
      const chapter = scene.chapters.find(({ id }) => id === target.id);
      if (!chapter) return null;
      return target.kind === "chapter" ? (
        <CheckpointPanel key={chapter.id} view={view} chapter={chapter} />
      ) : (
        <PanelFrame
          view={view}
          title={t("web.outlines.menu.notes", { count: chapter.notes.length })}
          context={chapter.title}
        >
          <RecordList>
            {chapter.notes.map((note, index) => (
              <RecordRow
                key={`${String(index)}:${note}`}
                title={note}
                line={
                  <PersonLine
                    name={scene.agent}
                    actor={view.actor(scene.agent, scene.harness)}
                  >
                    {" "}
                    · {chapter.time}
                  </PersonLine>
                }
              />
            ))}
          </RecordList>
        </PanelFrame>
      );
    }
    case "child": {
      const child = scene.children.find(({ id }) => id === target.id);
      if (!child) return null;
      return (
        <PanelFrame
          view={view}
          title={child.title}
          context={
            <PersonLine
              name={child.actor}
              actor={view.actor(child.actor, child.harness)}
            >
              {" "}
              · {childStatusLabel(t, child.status)}
            </PersonLine>
          }
        >
          <p dir="auto">{child.headline}</p>
          {child.waitingOn && (
            <span>
              {t.rich("web.outlines.panel.personAnswers", {
                person: () => (
                  <PersonLine
                    name={child.waitingOn ?? ""}
                    actor={view.actor(child.waitingOn ?? "")}
                  />
                ),
              })}
            </span>
          )}
          {child.href && (
            <PageLink href={child.href} navigate={view.onNavigate}>
              {t("web.outlines.menu.openLiveView")}
            </PageLink>
          )}
        </PanelFrame>
      );
    }
    case "outstanding": {
      const waiting = scene.requests.filter(
        ({ id }) => view.answers[id]?.status !== "recorded",
      );
      return (
        <PanelFrame
          view={view}
          title={t("web.outlines.panel.openQuestions")}
          context={scene.title}
        >
          {waiting.length > 0 ? (
            <RecordList>
              {waiting.map((ask) => (
                <RecordRow
                  key={ask.id}
                  title={ask.title}
                  line={
                    <PersonLine
                      name={ask.answerer}
                      actor={view.actor(ask.answerer)}
                    >
                      {" "}
                      · {ask.age}
                    </PersonLine>
                  }
                  onClick={() => {
                    view.open({ kind: "request", id: ask.id });
                  }}
                />
              ))}
            </RecordList>
          ) : (
            <p>{t("web.outlines.panel.noUnanswered")}</p>
          )}
        </PanelFrame>
      );
    }
  }
}
