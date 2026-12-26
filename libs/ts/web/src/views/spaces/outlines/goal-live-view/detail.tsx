"use client";

import { outlineWords } from "../outline-words";
import { useTranslations } from "#translator";
import { followRouteLink } from "../../../../shell/route-navigation";
import { ChevronLeft, ChevronRight } from "lucide-react";
import {
  memo,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import {
  DetailAction,
  DetailChapterAction,
  DetailColumn,
  DetailEvent,
  type DetailRow,
  DetailRecordLink,
  DetailRecordRow,
  DetailRequestRow,
  DetailSurface,
} from "@lorebay/ui/goal-live-road";
import { useActorDirectory } from "./actors";
import { openThing } from "./chapter-panel";
import { StoryTask } from "./now-card";
import type { Open } from "./address";
import { type Chapter, type Thing } from "./records";
import type { LiveView } from "./view-model";

export const DetailSheet = memo(function DetailSheet({
  chapter,
  view,
  open,
  turn,
  style,
  availableHeight,
}: {
  chapter: Chapter;
  view: LiveView;
  open: (target: Open) => void;
  turn: (chapter: string) => void;
  style: CSSProperties;
  availableHeight: number;
}) {
  const t = useTranslations();
  const actorFor = useActorDirectory();
  const at = view.scene.chapters.findIndex(({ id }) => id === chapter.id);
  const before = view.scene.chapters[at - 1];
  const after = view.scene.chapters[at + 1];
  const header = useRef<HTMLElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const [layout, setLayout] = useState({ room: 0, narrow: false });
  const [expanded, setExpanded] = useState<string>();
  const [compactShown, setCompactShown] = useState(0);
  const [compactPage, setCompactPage] = useState<{
    id: string;
    start: number;
  }>();
  const compact = availableHeight < 180;
  const compactStart = compactPage?.id === chapter.id ? compactPage.start : 0;

  useEffect(() => {
    const head = header.current;
    const columns = body.current;
    if (!head || !columns) return;
    const fit = () => {
      const { paddingTop, paddingBottom } = getComputedStyle(columns);
      const room = Math.max(
        0,
        availableHeight -
          head.offsetHeight -
          parseFloat(paddingTop) -
          parseFloat(paddingBottom),
      );
      const narrow = columns.clientWidth < 575;
      setLayout((current) =>
        current.room === room && current.narrow === narrow
          ? current
          : { room, narrow },
      );
    };
    const observer = new ResizeObserver(fit);
    observer.observe(head);
    observer.observe(columns);
    return () => {
      observer.disconnect();
    };
  }, [availableHeight, chapter.id]);

  const all = () => {
    open({ kind: "chapter", id: chapter.id });
  };
  const direct = chapter.things;
  const linked = useMemo(
    () => new Set(direct.flatMap(({ id, links = [] }) => [id, ...links])),
    [direct],
  );
  const related = useMemo(() => {
    const items = new Map<string, Thing>();
    if (!chapter.live) return items;
    const recorded = new Set(direct.map(({ id }) => id));
    const index = new Map<string, Thing>();
    for (const { things } of view.scene.chapters)
      for (const thing of things)
        for (const id of [thing.id, ...(thing.aliases ?? [])])
          if (!index.has(id)) index.set(id, thing);
    for (const id of linked) {
      const thing = index.get(id);
      if (thing && !recorded.has(thing.id)) items.set(thing.id, thing);
    }
    return items;
  }, [chapter.live, direct, linked, view.scene.chapters]);
  const records = (
    items: readonly Thing[],
    ...kinds: Thing["kind"][]
  ): DetailRow[] =>
    items
      .filter(({ kind }) => kinds.includes(kind))
      .map((record) => ({
        id: record.id,
        content: (
          <DetailRecordRow
            record={record}
            onClick={() => {
              openThing(view, record, open);
            }}
          />
        ),
      }));

  const events = (chapter.events ?? []).flatMap((event): DetailRow[] => {
    const repeatsHeadline = event.name === chapter.name;
    const lead = repeatsHeadline
      ? event.line.match(/^.*?(?:[.!?](?=\s|$)|$)/u)?.[0]
      : event.name;
    if (!lead || lead.replace(/[.!?]$/u, "") === chapter.name) return [];
    const excerpt = repeatsHeadline
      ? event.line.slice(lead.length).trim()
      : event.line;
    const id = event.key + ":" + String(event.revision) + ":" + event.kind;
    return [
      {
        id,
        content: (
          <DetailEvent
            actor={actorFor(event.who)}
            title={lead}
            date={event.date}
            excerpt={excerpt}
            open={expanded === id}
            onOpenChange={(open) => {
              setExpanded(open ? id : undefined);
            }}
          />
        ),
      },
    ];
  });

  const requests = chapter.live
    ? [...view.scene.asks]
        .filter((ask) => ask.about.some((id) => linked.has(id)))
        .sort(
          (first, second) =>
            Number(second.request.kind === "Question") -
            Number(first.request.kind === "Question"),
        )
        .map((ask): DetailRow => ({
          id: ask.id,
          content: (
            <DetailRequestRow
              actor={actorFor(ask.who)}
              title={ask.short}
              label={ask.title}
              onClick={() => {
                open({ kind: "request", id: ask.id });
              }}
            />
          ),
        }))
    : [];
  const decisions = [
    ...requests,
    ...records([...direct, ...related.values()], "decided", "dead-end"),
  ];
  const checks = records(direct, "checked");
  const results = records([...direct, ...related.values()], "made");
  const tasks = direct.filter(({ kind }) =>
    ["working", "waiting", "stopped"].includes(kind),
  );
  const done = chapter.tasksDone;
  const openTasks = Math.max(0, (chapter.tasksOpen ?? 0) - tasks.length);
  const failed = chapter.tasksFailed ?? 0;
  const summary =
    done || openTasks || failed
      ? t("web.goalOutlines.chapter.detailTaskSummary", {
          done,
          open: openTasks,
          failed,
          standing: view.standing ? "yes" : "no",
          beforeFailed: done || openTasks ? "yes" : "no",
        })
      : "";
  const taskLink = view.tasksHref;
  const taskRows: DetailRow[] = tasks.map((thing) => ({
    id: thing.id,
    content: <StoryTask thing={thing} view={view} open={open} detail />,
  }));
  if (summary)
    taskRows.push({
      id: "task-count",
      content: taskLink ? (
        <DetailRecordLink
          title={summary}
          href={taskLink}
          onClick={(event) => {
            followRouteLink(event, taskLink, view.navigate);
          }}
        />
      ) : (
        <p dir="auto">{summary}</p>
      ),
    });

  const keyEvents = { title: outlineWords.keyEvents(t), rows: events };
  const asked = { title: outlineWords.laneAsked(t), rows: decisions };
  const found = { title: outlineWords.laneChecked(t), rows: checks };
  const made = {
    title: chapter.live
      ? t("web.goalOutlines.chapter.resultsSoFar")
      : t("web.goalOutlines.chapter.results"),
    rows: results,
  };
  const work = { title: t("web.goalOutlines.work.tasks"), rows: taskRows };
  const lanes = [keyEvents, asked, found, made, work];
  const groups =
    compact || layout.narrow
      ? [chapter.live ? [work, keyEvents, asked, found, made] : lanes]
      : chapter.live
        ? [[keyEvents], [work, asked, found, made]]
        : [[keyEvents], [asked, found, made, work]];
  const columns = groups.filter((list) => list.some(({ rows }) => rows.length));
  const recordCount = lanes.reduce((total, { rows }) => total + rows.length, 0);
  const remaining = compact ? recordCount - compactStart - compactShown : 0;
  const showRecords = () => {
    if (remaining > 0 && compactShown > 0) {
      setExpanded(undefined);
      setCompactPage({ id: chapter.id, start: compactStart + compactShown });
    } else all();
  };

  return (
    <DetailSurface
      style={style}
      data-detail-sheet=""
      data-open-chapter={chapter.id}
      data-hud=""
      compact={compact}
      headingRef={header}
      columnsRef={body}
      heading={{
        title: chapter.name,
        context: chapter.ended
          ? t("web.goalOutlines.chapter.datesEnded", {
              dates: chapter.dates,
              ended: chapter.ended,
            })
          : chapter.dates,
        actions: (
          <>
            <DetailAction size="sm" variant="secondary" onClick={showRecords}>
              {remaining > 0
                ? t("web.goalOutlines.chapter.more", { count: remaining })
                : t("web.goalOutlines.chapter.records")}
            </DetailAction>
            {view.scene.plan && (
              <DetailAction
                size="sm"
                variant="ghost"
                onClick={() => {
                  open({ kind: "plan" });
                }}
              >
                {t("web.goalOutlines.plan.title")}
              </DetailAction>
            )}
            <DetailChapterAction
              variant="ghost"
              size="sm"
              icon={ChevronLeft}
              label={outlineWords.previousChapter(t)}
              disabled={!before}
              onClick={() => {
                if (before) turn(before.id);
              }}
            />
            <DetailChapterAction
              variant="ghost"
              size="sm"
              icon={ChevronRight}
              label={outlineWords.nextChapter(t)}
              disabled={!after}
              onClick={() => {
                if (after) turn(after.id);
              }}
            />
          </>
        ),
      }}
      columns={{
        single: columns.length < 2,
        empty: columns.length ? undefined : t("web.goalOutlines.chapter.empty"),
      }}
    >
      {layout.room > 0 &&
        columns.map((group, index) => (
          <DetailColumn
            key={
              chapter.id + ":" + String(columns.length) + ":" + String(index)
            }
            lanes={group}
            room={layout.room}
            all={all}
            expanded={expanded}
            onCompactFit={compact ? setCompactShown : undefined}
            compactStart={compact ? compactStart : undefined}
          />
        ))}
    </DetailSurface>
  );
});
