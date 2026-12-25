"use client";

import {
  count,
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
  laneFor,
  lanes,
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
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const events = chapter.records.filter(({ kind }) => !laneFor(kind));
  function group(
    name: string,
    records: readonly TaskLiveRecord[],
    limit: number,
    dated = false,
  ) {
    const more = expanded.has(name);
    if (!records.length) return null;
    return (
      <section key={name} className={css.recordGroup}>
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
              if (more) next.delete(name);
              else next.add(name);
              setExpanded(next);
            }}
          >
            {more
              ? "Show fewer"
              : `Show ${String(records.length - limit)} more`}
          </Button>
        )}
      </section>
    );
  }
  const groups = [];
  let remaining = preview ?? 6;
  for (const lane of lanes) {
    const records = chapter.records.filter(
      ({ kind }) => laneFor(kind) === lane,
    );
    const limit =
      preview === undefined ? 6 : Math.min(remaining, records.length);
    if (preview !== undefined) remaining -= limit;
    if (limit > 0) groups.push(group(lane, records, limit));
  }
  const { state } = chapter;
  if (state === "loading")
    return (
      <p className={css.muted} role="status">
        Loading this chapter…
      </p>
    );
  if (state === "unavailable")
    return <p className={css.muted}>This chapter isn’t available.</p>;
  if (state)
    return (
      <div className={css.failed} role="alert">
        <p>Couldn’t load this chapter.</p>
        <Button size="page-action" density="compact" onClick={state.retry}>
          Retry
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
          group("Key events", events, preview ?? 6, true)
        ) : (
          <p className={css.muted}>No key events in this chapter.</p>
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
            {count(chapter.notes.length, "note")}
          </Button>
        )}
        {preview === undefined && childrenAtChapter.length > 0 && (
          <section className={css.recordGroup}>
            <h3>Child tasks</h3>
            {childrenAtChapter.map((child) => (
              <OutlineActionRow key={child.id} action={childAction?.(child)}>
                <DetailRequestRow
                  actor={actor(child.actor, child.harness)}
                  title={child.title}
                  label={child.title}
                  taskRecord={{ meta: child.status }}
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
