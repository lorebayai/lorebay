"use client";

import { useTranslations } from "#translator";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import { Icon } from "../../../icon";
import { InlineOverflow } from "../../../styles/inline-overflow";
import {
  ArrowUpRight,
  ChevronDown,
  CircleCheck,
  CircleDot,
  CircleX,
} from "lucide-react";
import { useId, type ReactNode, type Ref } from "react";
import css from "./goal-history-list.module.css";

type Person = { name: string; initial: string };
export type ChapterActor =
  | { kind: "person"; person: Person }
  | {
      kind: "agent";
      agent: Pick<AgentMarkProps, "name" | "letter" | "harness" | "tone">;
    };

export type ChapterEvent = {
  id: string;
  time: string;
  actor: ChapterActor | { kind: "text"; name: string };
  text: string;
  terms?: string;
  quote?: string;
  href: string;
};

export type GoalHistoryChapter = {
  id: string;
  dates: string;
  title: string;
  summary: string;
  actor?: ChapterActor;
  result?: { label: string; preview: FileThumbnailPreview };
  live?: boolean;
  hasFailure?: boolean;
  href: string;
  events: readonly ChapterEvent[];
};

function Actor({ actor }: { actor: ChapterEvent["actor"] }) {
  if (actor.kind === "text" && !actor.name) return <span aria-hidden="true" />;
  if (actor.kind === "text")
    return <bdi className={css.person}>{actor.name}</bdi>;
  if (actor.kind === "agent") return <AgentMark {...actor.agent} nested />;

  return (
    <span className={css.person}>
      <Avatar size="sm" aria-hidden="true">
        <AvatarFallback>{actor.person.initial}</AvatarFallback>
      </Avatar>
      {actor.person.name}
    </span>
  );
}

function Chapter({
  chapter,
  selected,
  onSelect,
  onCopy,
  copyFallback,
  initialChapterRef,
}: {
  chapter: GoalHistoryChapter;
  selected: boolean;
  onSelect: (id?: string) => void;
  onCopy: (href: string) => void;
  copyFallback?: ReactNode;
  initialChapterRef?: Ref<HTMLButtonElement>;
}) {
  const t = useTranslations();
  const id = useId();
  return (
    <article className={css.chapter} aria-labelledby={id}>
      <div className={css.chapterRow}>
        <button
          type="button"
          className={css.chapterControl}
          ref={selected ? initialChapterRef : undefined}
          aria-expanded={selected}
          aria-controls={id + "-events"}
          aria-labelledby={id + "-words"}
          onClick={() => {
            onSelect(selected ? undefined : chapter.id);
          }}
        />
        <Icon
          icon={
            chapter.hasFailure
              ? CircleX
              : chapter.live
                ? CircleDot
                : CircleCheck
          }
          className={
            chapter.hasFailure
              ? css.failIcon
              : chapter.live
                ? css.liveIcon
                : css.doneIcon
          }
        />
        <span className={css.headline} id={id + "-words"}>
          <InlineOverflow as="span" className={css.chapterQuote}>
            <q id={id}>{chapter.title}</q>
          </InlineOverflow>
        </span>
        {chapter.hasFailure && (
          <span className={css.failedLabel}>
            {t("ui.goalCards.goalHistory.failed")}
          </span>
        )}
        <span className={css.date}>{chapter.dates}</span>
        <Icon icon={ChevronDown} className={css.chevron} />
      </div>

      <div className={css.events} id={id + "-events"} hidden={!selected}>
        {(chapter.actor || chapter.summary || chapter.result) && (
          <div className={css.chapterMeta}>
            {chapter.actor && <Actor actor={chapter.actor} />}
            {chapter.summary && (
              <span className={css.chapterNote}>{chapter.summary}</span>
            )}
            {chapter.result && (
              <span
                className={css.cover}
                role="img"
                aria-label={chapter.result.label}
              >
                <FileThumbnail preview={chapter.result.preview} fit="wide" />
              </span>
            )}
          </div>
        )}
        <div className={css.eventHeader}>
          <h3>{t("ui.goalCards.goalHistory.keyEvents")}</h3>
          {chapter.href && (
            <Button
              size="page-action"
              variant="ghost"
              onClick={() => {
                onCopy(chapter.href);
              }}
            >
              {t("ui.goalCards.goalHistory.copyLink")}
            </Button>
          )}
        </div>
        {copyFallback && <div className={css.copyFallback}>{copyFallback}</div>}
        <ul>
          {chapter.events.map((event) => {
            const Tag = event.href ? "a" : "div";
            return (
              <li key={event.id}>
                <Tag className={css.event} href={event.href || undefined}>
                  <span className={css.date}>{event.time}</span>
                  <Actor actor={event.actor} />
                  <span className={css.eventWords}>
                    {event.terms && <strong>{event.terms}</strong>}
                    {event.text && <span>{event.text}</span>}
                    {event.quote && <q>{event.quote}</q>}
                  </span>
                  {event.href && (
                    <Icon icon={ArrowUpRight} className={css.eventArrow} />
                  )}
                </Tag>
              </li>
            );
          })}
        </ul>
      </div>
    </article>
  );
}

export type GoalHistoryListProps = {
  selected?: string;
  onSelect: (chapter?: string) => void;
  initialChapterRef?: Ref<HTMLButtonElement>;
  onCopyChapter: (href: string) => void;
  renderCopyFallback?: (chapter: GoalHistoryChapter) => ReactNode;
  count?: string;
  recent: readonly GoalHistoryChapter[];
  earlier: readonly {
    month: string;
    label?: string;
    chapters: readonly GoalHistoryChapter[];
  }[];
};

export function GoalHistoryList(props: GoalHistoryListProps) {
  const t = useTranslations();
  const historyId = useId();
  const chapter = (item: GoalHistoryChapter) => (
    <Chapter
      key={item.id}
      chapter={item}
      selected={props.selected === item.id}
      onSelect={props.onSelect}
      onCopy={props.onCopyChapter}
      copyFallback={props.renderCopyFallback?.(item)}
      initialChapterRef={props.initialChapterRef}
    />
  );
  return (
    <section aria-labelledby={historyId} className={css.history}>
      <div className={css.historyHeader}>
        <h2 id={historyId}>{t("ui.goalCards.goalHistory.heading")}</h2>
        {props.count && <span>{props.count}</span>}
      </div>
      <Card className={css.chapters}>
        {props.recent.map(chapter)}
        {props.earlier.map((group) => (
          <details
            className={css.month}
            key={group.month}
            open={
              group.chapters.some((item) => item.id === props.selected) ||
              undefined
            }
          >
            <summary>
              <strong>{group.month}</strong>
              {group.label && <span>{group.label}</span>}
              <Icon icon={ChevronDown} className={css.chevron} />
            </summary>
            {group.chapters.map(chapter)}
          </details>
        ))}
      </Card>
    </section>
  );
}
