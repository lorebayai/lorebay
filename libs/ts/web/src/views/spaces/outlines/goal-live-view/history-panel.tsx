"use client";

import { RecordList } from "@lorebay/ui/goal-live-road";
import { PageListState } from "../../../../shell/state-view";
import { PersonLine } from "./request-panel";
import { RecordRow as Row } from "@lorebay/ui/goal-live-road";
import { EventRows } from "./chapter-panel";
import type { Chapter } from "./records";
import css from "./panel-content.module.css";
import type { PanelSelection, LiveView } from "./view-model";

export function Notes({ chapter, view }: { chapter: Chapter; view: LiveView }) {
  return (
    <RecordList>
      {(chapter.notesList ?? []).map((note) => (
        <Row
          key={note}
          title={note}
          line={<PersonLine name={chapter.by ?? view.scene.agent} />}
        />
      ))}
    </RecordList>
  );
}

export function History({
  view,
  open,
  earlierPeriods,
}: {
  view: LiveView;
  open: PanelSelection;
  earlierPeriods?: readonly Chapter[];
}) {
  if (earlierPeriods)
    return earlierPeriods.length > 0 ? (
      <RecordList>
        {earlierPeriods.toReversed().map((chapter) => (
          <Row
            key={chapter.id}
            title={chapter.name}
            line={`${chapter.dates} · ${chapter.spend ?? "Spend not reported"}`}
            onClick={() => {
              open({ kind: "chapter", id: chapter.id });
            }}
          />
        ))}
      </RecordList>
    ) : (
      <PageListState title="No earlier periods yet." line={null} />
    );

  const chapters = [...view.scene.chapters].reverse();
  return (
    <div className={css.records}>
      {view.scene.ended && <p className={css.paragraph}>{view.scene.ended}</p>}
      {chapters.length === 0 ? (
        <PageListState title="No chapters yet." line={null} />
      ) : (
        <div className={css.records} role="feed" aria-label="Goal chapters">
          {chapters.map((chapter, index) => {
            const openChapter = () => {
              open({ kind: "chapter", id: chapter.id });
            };
            return (
              <article
                key={chapter.id}
                className={css.group}
                aria-label={chapter.name}
                aria-posinset={index + 1}
                aria-setsize={chapters.length}
              >
                <RecordList>
                  <Row
                    title={chapter.name}
                    line={chapter.dates}
                    onClick={openChapter}
                  />
                </RecordList>
                <EventRows chapter={chapter} openChapter={openChapter} />
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
