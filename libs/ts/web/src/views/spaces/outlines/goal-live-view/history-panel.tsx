"use client";

import { useTranslations } from "#translator";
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
  const t = useTranslations();
  if (earlierPeriods)
    return earlierPeriods.length > 0 ? (
      <RecordList>
        {earlierPeriods.toReversed().map((chapter) => (
          <Row
            key={chapter.id}
            title={chapter.name}
            line={t("web.goalOutlines.history.period", {
              dates: chapter.dates,
              spend:
                chapter.spend ?? t("web.goalOutlines.history.spendMissing"),
            })}
            onClick={() => {
              open({ kind: "chapter", id: chapter.id });
            }}
          />
        ))}
      </RecordList>
    ) : (
      <PageListState
        title={t("web.goalOutlines.history.noPeriods")}
        line={null}
      />
    );

  const chapters = [...view.scene.chapters].reverse();
  return (
    <div className={css.records}>
      {view.scene.ended && <p className={css.paragraph}>{view.scene.ended}</p>}
      {chapters.length === 0 ? (
        <PageListState
          title={t("web.goalOutlines.history.noChapters")}
          line={null}
        />
      ) : (
        <div
          className={css.records}
          role="feed"
          aria-label={t("web.goalOutlines.history.chapters")}
        >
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
