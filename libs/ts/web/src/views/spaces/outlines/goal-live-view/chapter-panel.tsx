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
import { PersonAttribution } from "./request-panel";
import { type Chapter, type ScopedChapter, type Thing } from "./records";
import css from "./panel-content.module.css";
import type { LiveView, OpenGoalPanel, PanelSelection } from "./view-model";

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
  const ask =
    view.askFor(thing.id) ??
    view.scene.otherAsks?.find(
      (ask) => ask.id === thing.requestId || ask.about.includes(thing.id),
    );
  if (ask) open({ kind: "request", id: ask.id });
  else if (thing.kind === "made" && thing.href) view.navigate(thing.href);
  else
    open({
      kind: ["working", "waiting", "stopped"].includes(thing.kind)
        ? "task"
        : "record",
      id: thing.id,
    });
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
                  {event.who ? (
                    <PersonAttribution
                      name={event.who}
                      date={event.date}
                      agent={event.kind === "round" || event.kind === "update"}
                      revision={
                        event.kind === "round" || event.kind === "read-back"
                          ? event.revision
                          : undefined
                      }
                    />
                  ) : (
                    <bdi>{event.date}</bdi>
                  )}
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
}: {
  chapter: Chapter & Pick<ScopedChapter, "checks">;
  view: LiveView;
  open: OpenGoalPanel;
  periodPanel?: boolean;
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
      {!chapter.live && !!chapter.checks?.length && (
        <section className={css.group}>
          <h3>{t("web.goalOutlines.request.checks")}</h3>
          <RecordList>
            {chapter.checks.map((check) => (
              <Row
                key={check.id}
                title={check.name}
                line={check.words}
                mark={<Pip state={check.state} size={20} />}
              />
            ))}
          </RecordList>
        </section>
      )}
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
                  line={
                    <>
                      <span>{thing.line}</span>
                      {thing.who ? (
                        <span className={css.attribution}>
                          <PersonAttribution
                            name={thing.who}
                            date={thing.date}
                            agent={thing.byAgent}
                          />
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
