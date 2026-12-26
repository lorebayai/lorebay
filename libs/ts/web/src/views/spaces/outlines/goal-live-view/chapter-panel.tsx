"use client";

import type { Translate } from "@lorebay/ui/messages";
import { outlineWords } from "../outline-words";
import { useTranslations } from "#translator";
import { RecordList } from "@lorebay/ui/goal-live-road";
import {
  Pip,
  RecordRow as Row,
  StationGlyph,
} from "@lorebay/ui/goal-live-road";
import {
  GoalThingMenu,
  type OpenGoalPanel,
  type OpenGoalSuggest,
} from "./goal-outline-menus";
import { PersonLine } from "./request-panel";
import { type Chapter, type Thing } from "./records";
import css from "./panel-content.module.css";
import type { LiveView, PanelSelection } from "./view-model";

const groupKinds = [
  {
    name: (t: Translate) => outlineWords.laneAsked(t),
    kinds: ["decided", "dead-end"],
  },
  { name: (t: Translate) => outlineWords.laneChecked(t), kinds: ["checked"] },
  {
    name: (t: Translate) => t("web.goalOutlines.chapter.results"),
    kinds: ["made"],
  },
  {
    tasks: true,
    name: (t: Translate) => t("web.goalOutlines.work.tasks"),
    kinds: ["working", "waiting", "stopped"],
  },
] as const;

export function openThing(view: LiveView, thing: Thing, open: PanelSelection) {
  const ask = view.askFor(thing.id);
  if (ask) {
    open({ kind: "request", id: ask.id });
  } else {
    open({
      kind: ["working", "waiting", "stopped"].includes(thing.kind)
        ? "task"
        : "record",
      id: thing.id,
    });
  }
}

export function EventRows({
  chapter,
  openChapter,
}: {
  chapter: Chapter;
  openChapter?: () => void;
}) {
  const t = useTranslations();
  if (!chapter.events?.length) return null;
  return (
    <section className={css.group}>
      <h3>{outlineWords.keyEvents(t)}</h3>
      <RecordList>
        {chapter.events.map((event) => (
          <Row
            key={`${event.kind}:${event.key}:${String(event.revision)}`}
            title={event.name}
            onClick={openChapter}
            line={
              <>
                <span>{event.line}</span>
                <span className={css.attribution}>
                  <PersonLine name={event.who}>
                    {t("web.goalOutlines.chapter.dateSuffix", {
                      date: event.date,
                    })}
                  </PersonLine>
                  {(event.kind === "round" || event.kind === "read-back") &&
                    t("web.goalOutlines.chapter.revisionSuffix", {
                      revision: event.revision,
                    })}
                </span>
              </>
            }
          />
        ))}
      </RecordList>
    </section>
  );
}

export function ChapterRecords({
  chapter,
  view,
  open,
  periodPanel,
  onSuggest,
}: {
  chapter: Chapter;
  view: LiveView;
  open: OpenGoalPanel;
  periodPanel?: boolean;
  onSuggest?: OpenGoalSuggest;
}) {
  const t = useTranslations();
  const spend = periodPanel ? undefined : chapter.spend;
  return (
    <div className={css.records}>
      {periodPanel && (
        <div className={css.periodDetail}>
          <h2>{chapter.name}</h2>
          <p>
            {t("web.goalOutlines.chapter.periodSummary", {
              done: chapter.tasksDone,
              spend:
                chapter.spend ?? t("web.goalOutlines.history.spendMissing"),
            })}
          </p>
        </div>
      )}
      {chapter.ended && <p className={css.paragraph}>{chapter.ended}</p>}
      <EventRows chapter={chapter} />
      {groupKinds.map((group) => {
        const { kinds } = group;
        const entries = chapter.things.filter((thing) =>
          (kinds as readonly string[]).includes(thing.kind),
        );
        const done = periodPanel ? 0 : chapter.tasksDone;
        const failed = chapter.tasksFailed ?? 0;
        const openTasks = chapter.tasksOpen ?? 0;
        const summary =
          "tasks" in group && (done || failed || openTasks)
            ? t("web.goalOutlines.chapter.taskSummary", {
                done,
                failed,
                open: openTasks,
                standing: view.standing ? "yes" : "no",
                beforeOpen: done || failed ? "yes" : "no",
              })
            : "";
        if (!entries.length && !summary) return null;
        return (
          <section key={kinds[0]} className={css.group}>
            <h3>{group.name(t)}</h3>
            {summary && <p className={css.paragraph}>{summary}</p>}
            <RecordList>
              {entries.map((thing) => (
                <Row
                  key={thing.id}
                  title={thing.title}
                  action={
                    view.phone && onSuggest ? (
                      <GoalThingMenu
                        thing={thing}
                        view={view}
                        open={open}
                        onSuggest={onSuggest}
                      />
                    ) : undefined
                  }
                  line={
                    <>
                      <span>{thing.line}</span>
                      {thing.who ? (
                        <span className={css.attribution}>
                          <PersonLine name={thing.who}>
                            {thing.date &&
                              t("web.goalOutlines.chapter.dateSuffix", {
                                date: thing.date,
                              })}
                          </PersonLine>
                        </span>
                      ) : thing.date ? (
                        <span>{thing.date}</span>
                      ) : null}
                    </>
                  }
                  mark={
                    thing.kind === "checked" && thing.state ? (
                      <Pip
                        state={
                          thing.state === "review" || thing.state === "shipped"
                            ? "unchecked"
                            : thing.state
                        }
                        size={20}
                      />
                    ) : thing.kind === "dead-end" ? (
                      <StationGlyph kind="deadEnd" />
                    ) : thing.kind === "made" ? (
                      <StationGlyph kind="document" />
                    ) : undefined
                  }
                  onClick={() => {
                    openThing(view, thing, open);
                  }}
                />
              ))}
            </RecordList>
          </section>
        );
      })}
      {(chapter.notes > 0 || chapter.plan || spend) && (
        <RecordList>
          {chapter.plan && (
            <Row
              title={chapter.plan}
              mark={<StationGlyph kind="plan" />}
              onClick={
                chapter.live
                  ? () => {
                      open({ kind: "plan" });
                    }
                  : undefined
              }
            />
          )}
          {chapter.notes > 0 && (
            <Row
              title={outlineWords.notes(t, { count: chapter.notes })}
              onClick={() => {
                open({ kind: "notes", id: chapter.id });
              }}
            />
          )}
          {spend && (
            <Row title={t("web.goalOutlines.history.spend")} line={spend} />
          )}
        </RecordList>
      )}
    </div>
  );
}
