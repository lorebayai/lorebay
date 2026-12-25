"use client";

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
import { count, type Chapter, type Thing } from "./records";
import css from "./panel-content.module.css";
import type { LiveView, PanelSelection } from "./view-model";

const groupKinds = [
  { name: "Asked and decided", kinds: ["decided", "dead-end"] },
  { name: "Checked and found", kinds: ["checked"] },
  { name: "Results", kinds: ["made"] },
  { name: "Tasks", kinds: ["working", "waiting", "stopped"] },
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
  if (!chapter.events?.length) return null;
  return (
    <section className={css.group}>
      <h3>Key events</h3>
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
                  <PersonLine name={event.who}>{` · ${event.date}`}</PersonLine>
                  {(event.kind === "round" || event.kind === "read-back") &&
                    ` · revision ${String(event.revision)}`}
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
  const spend = periodPanel ? undefined : chapter.spend;
  return (
    <div className={css.records}>
      {periodPanel && (
        <div className={css.periodDetail}>
          <h2>{chapter.name}</h2>
          <p>
            {count(chapter.tasksDone, "task")} ended ·{" "}
            {chapter.spend ?? "Spend not reported"}
          </p>
        </div>
      )}
      {chapter.ended && <p className={css.paragraph}>{chapter.ended}</p>}
      <EventRows chapter={chapter} />
      {groupKinds.map(({ name, kinds }) => {
        const entries = chapter.things.filter((thing) =>
          (kinds as readonly string[]).includes(thing.kind),
        );
        const summary =
          name === "Tasks"
            ? [
                !periodPanel &&
                  chapter.tasksDone &&
                  `${count(chapter.tasksDone, "task")} ${view.standing ? "ended" : "done"}`,
                chapter.tasksFailed && `${String(chapter.tasksFailed)} failed`,
                chapter.tasksOpen && `${String(chapter.tasksOpen)} open`,
              ]
                .filter(Boolean)
                .join(" · ")
            : "";
        if (!entries.length && !summary) return null;
        return (
          <section key={name} className={css.group}>
            <h3>{name}</h3>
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
                            {thing.date && ` · ${thing.date}`}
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
              title={count(chapter.notes, "note")}
              onClick={() => {
                open({ kind: "notes", id: chapter.id });
              }}
            />
          )}
          {spend && <Row title="Spend" line={spend} />}
        </RecordList>
      )}
    </div>
  );
}
