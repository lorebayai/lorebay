"use client";

import { useTranslations } from "#translator";
import {
  DetailRequestRow,
  DetailSurface,
  type RoadActor,
} from "@lorebay/ui/goal-live-road";
import { Button } from "@lorebay/ui/button";
import { ChevronRight, GitBranch } from "lucide-react";
import { Icon } from "@lorebay/ui/icon";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { useState, type ReactNode } from "react";
import { OutlineActionRow } from "../outline-menu";
import {
  childStatusLabel,
  laneCodes,
  laneFor,
  laneLabel,
  type TaskLiveChapter,
  type TaskLiveChild,
  type TaskLiveRecord,
  type TaskLiveSelection,
} from "./model";
import css from "./task-live-view.module.css";

export interface ChapterBodyProps {
  chapter: TaskLiveChapter;
  childrenAtChapter: readonly TaskLiveChild[];
  actor: (name: string, harness?: string) => RoadActor;
  open: (selection: TaskLiveSelection, origin?: HTMLElement) => void;
  preview?: number;
  recordAction?: (record: TaskLiveRecord) => ReactNode;
  childAction?: (child: TaskLiveChild) => ReactNode;
}

export function recordSelection(record: TaskLiveRecord): TaskLiveSelection {
  return { kind: "record", id: record.id, revision: record.revision };
}

export function ChapterBody({
  chapter,
  childrenAtChapter,
  actor,
  open,
  preview,
  recordAction,
  childAction,
}: ChapterBodyProps) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const events = chapter.records.filter(({ kind }) => !laneFor(kind));
  function group(
    key: string,
    name: string,
    records: readonly TaskLiveRecord[],
    limit: number,
    dated = false,
  ) {
    const more = expanded.has(key);
    if (!records.length) return null;
    return (
      <section key={key} className={css.recordGroup}>
        <h3>{name}</h3>
        {(more ? records : records.slice(0, limit)).map((record) => (
          <div key={`${record.id}:${String(record.revision)}`}>
            <OutlineActionRow action={recordAction?.(record)}>
              <DetailRequestRow
                actor={actor(record.actor, record.harness)}
                title={record.title}
                label={record.title}
                taskRecord={{
                  meta: record.mark,
                  date: dated ? record.when : undefined,
                }}
                onClick={() => {
                  open(recordSelection(record));
                }}
              />
            </OutlineActionRow>
            {record.deadEnd && (
              <p className={css.deadEnd}>
                <Icon icon={GitBranch} /> {record.deadEnd}
              </p>
            )}
          </div>
        ))}
        {preview === undefined && records.length > limit && (
          <Button
            variant="ghost"
            size="page-action"
            density="compact"
            onClick={() => {
              const next = new Set(expanded);
              if (more) next.delete(key);
              else next.add(key);
              setExpanded(next);
            }}
          >
            {more
              ? t("web.outlines.chapter.showFewer")
              : t("web.outlines.chapter.showMore", {
                  count: records.length - limit,
                })}
          </Button>
        )}
      </section>
    );
  }
  const groups = [];
  let remaining = preview ?? 6;
  for (const lane of laneCodes) {
    const records = chapter.records.filter(
      ({ kind }) => laneFor(kind) === lane,
    );
    const limit =
      preview === undefined ? 6 : Math.min(remaining, records.length);
    if (preview !== undefined) remaining -= limit;
    if (limit > 0) groups.push(group(lane, laneLabel(t, lane), records, limit));
  }
  const { state } = chapter;
  if (state === "loading")
    return (
      <p className={css.muted} role="status">
        {t("web.outlines.chapter.loading")}
      </p>
    );
  if (state === "unavailable")
    return <p className={css.muted}>{t("web.outlines.chapter.unavailable")}</p>;
  if (state)
    return (
      <div className={css.failed} role="alert">
        <p>{t("web.outlines.chapter.loadFailed")}</p>
        <Button size="page-action" density="compact" onClick={state.retry}>
          {t("web.outlines.chapter.retry")}
        </Button>
      </div>
    );
  return (
    <DetailSurface variant="task-checkpoint" columns={{}}>
      {preview === undefined && chapter.body && (
        <div className={css.prose}>
          <MarkdownView
            markdown={chapter.body}
            variant="compact"
            headingLevel={3}
            topDepth="first"
          />
        </div>
      )}
      <div>
        {events.length ? (
          group(
            "events",
            t("web.outlines.chapter.keyEvents"),
            events,
            preview ?? 6,
            true,
          )
        ) : (
          <p className={css.muted}>{t("web.outlines.chapter.noKeyEvents")}</p>
        )}
      </div>
      <div>
        {groups}
        {preview === undefined && chapter.notes.length > 0 && (
          <Button
            size="page-action"
            density="compact"
            variant="ghost"
            trailingIcon={ChevronRight}
            onClick={() => {
              open({ kind: "notes", id: chapter.id });
            }}
          >
            {t("web.outlines.menu.notes", { count: chapter.notes.length })}
          </Button>
        )}
        {preview === undefined && childrenAtChapter.length > 0 && (
          <section className={css.recordGroup}>
            <h3>{t("web.outlines.chapter.childTasks")}</h3>
            {childrenAtChapter.map((child) => (
              <OutlineActionRow key={child.id} action={childAction?.(child)}>
                <DetailRequestRow
                  actor={actor(child.actor, child.harness)}
                  title={child.title}
                  label={child.title}
                  taskRecord={{ meta: childStatusLabel(t, child.status) }}
                  onClick={() => {
                    open({ kind: "child", id: child.id });
                  }}
                />
              </OutlineActionRow>
            ))}
          </section>
        )}
      </div>
    </DetailSurface>
  );
}
