"use client";

import { useTranslations } from "#translator";
import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Fragment, useRef, type KeyboardEvent, type ReactNode } from "react";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import { CheckPip } from "../../goals/check-pips";
import { StatusLabel } from "../../shared/status-label";
import { useElapsedMinutes } from "../now-line/elapsed-minutes";
import styles from "./chapter-spine.module.css";

export type ChapterSpineEvent =
  | { kind: "waiting"; who: string; viewer?: string }
  | {
      kind: "action";
      actor: string;
      initials: string;
      image?: string;
      action: string;
      when: string;
    };

export interface ChapterSpineChapter {
  /** One-based chapter number. An unnumbered entry records the run outcome. */
  number?: number;
  when: string;
  headline: string;
  state?: "closed" | "live" | "failed" | "ended";
  event?: ChapterSpineEvent;
  counts?: { checks?: number; files?: number; notes?: number };
  /** Start label and Unix time in milliseconds of the latest change. */
  timing?: { started: string; lastChangedAt: number };
}

export interface ChapterSpineHistory {
  when: string;
  /** Earlier chapters in chronological order. */
  chapters: readonly ChapterSpineHistoryChapter[];
}

export type ChapterSpineHistoryChapter = Pick<
  ChapterSpineChapter,
  "when" | "headline"
> & { number: number; state?: "closed" | "failed" };

export type ChapterSpineProps = Omit<PartProps<"div">, "children"> & {
  /** Chapters in chronological order. */
  chapters: readonly ChapterSpineChapter[];
} & (
    | { variant?: "across"; earlier?: ChapterSpineHistory; label?: string }
    | { variant: "down" | "sentence"; earlier?: never; label?: never }
  );

export type ChapterSpineCellProps = Omit<PartProps<"div">, "children"> & {
  chapter: ChapterSpineChapter;
  first?: boolean;
  /** Outcome text beside the date when the outcome shares a chapter column. */
  endLabel?: string;
};

const markStates = {
  closed: "passed",
  live: "unchecked",
  failed: "failed",
  ended: "passed",
} as const;

function ChapterMark({ state = "closed" }: Pick<ChapterSpineChapter, "state">) {
  const t = useTranslations();
  return (
    <CheckPip
      state={markStates[state]}
      aria-label={t("ui.tasks.chapterSpine.mark", { state })}
    />
  );
}

function ChapterEvent({ event }: { event: ChapterSpineEvent }) {
  if (event.kind === "waiting") {
    return (
      <StatusLabel
        object="request"
        state="waiting"
        who={event.who}
        viewer={event.viewer}
      />
    );
  }

  return (
    <>
      <Avatar size="xs" role="img" aria-label={event.actor}>
        {event.image && <AvatarImage alt="" src={event.image} />}
        <AvatarFallback>{event.initials}</AvatarFallback>
      </Avatar>
      <span>
        {event.action} · <span className={styles.mono}>{event.when}</span>
      </span>
    </>
  );
}

/** Renders one across cell for a host that owns the grid columns and scrolling. */
export function ChapterSpineCell({
  chapter,
  first,
  endLabel,
  className,
  render,
  ...props
}: ChapterSpineCellProps) {
  const t = useTranslations();
  const state = chapter.state ?? "closed";
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.cell, className),
        "data-state": state,
        "data-first": first || undefined,
        "data-chapter": chapter.number,
        children: (
          <>
            <span className={styles.dot}>
              <ChapterMark state={state} />
            </span>
            <p className={styles.when}>
              {chapter.number !== undefined && (
                <span className={styles.mono}>{chapter.number}</span>
              )}
              <span>{chapter.when}</span>
              {state === "live" && (
                <strong className={styles.now}>
                  {t("ui.tasks.chapterSpine.now")}
                </strong>
              )}
              {endLabel && <strong className={styles.now}>{endLabel}</strong>}
            </p>
            <p className={styles.headline}>{chapter.headline}</p>
            {chapter.event && (
              <div className={styles.event}>
                <ChapterEvent event={chapter.event} />
              </div>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

function EarlierCell({
  earlier,
  reveal,
}: {
  earlier: ChapterSpineHistory;
  reveal: () => void;
}) {
  const t = useTranslations();
  const total = earlier.chapters.length;
  const stopped = earlier.chapters.filter(
    ({ state }) => state === "failed",
  ).length;
  return (
    <div className={styles.cell} data-first="true">
      <span className={styles.dot}>
        <ChapterMark />
      </span>
      <p className={styles.when}>{earlier.when}</p>
      <div className={cx(styles.headline, styles.earlierHeading)}>
        <CollapsibleTrigger
          className={styles.more}
          onFocus={reveal}
          onClick={reveal}
        >
          <span className={styles.showEarlier}>
            {t("ui.tasks.chapterSpine.showEarlier", { count: total })}
          </span>
          <span className={styles.hideEarlier}>
            {t("ui.tasks.chapterSpine.hideEarlier", { count: total })}
          </span>
        </CollapsibleTrigger>
      </div>
      <div className={styles.event}>
        <span className={styles.tally}>
          <CheckPip state="passed" aria-hidden="true" />
          {t("ui.tasks.chapterSpine.closedCount", { count: total - stopped })}
        </span>
        {stopped > 0 && (
          <span className={styles.tally}>
            <CheckPip state="failed" aria-hidden="true" />
            {t("ui.tasks.chapterSpine.stoppedCount", { count: stopped })}
          </span>
        )}
      </div>
    </div>
  );
}

function scrollHistoryOnArrow(event: KeyboardEvent<HTMLDivElement>) {
  const track = event.currentTarget;
  if (
    event.defaultPrevented ||
    event.target !== track ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey ||
    (event.key !== "ArrowLeft" && event.key !== "ArrowRight") ||
    track.scrollWidth <= track.clientWidth
  ) {
    return;
  }

  // The browser's animated 40px arrow step can outlast focus moving to the disclosure.
  event.preventDefault();
  track.scrollBy({
    left: event.key === "ArrowRight" ? 40 : -40,
    behavior: "instant",
  });
}

function Across({
  chapters,
  earlier,
  label,
}: Pick<ChapterSpineProps, "chapters" | "earlier" | "label">) {
  const t = useTranslations();
  const trackRef = useRef<HTMLDivElement>(null);
  const history = earlier?.chapters.length ? earlier : undefined;
  const track = (
    <div
      ref={trackRef}
      className={styles.track}
      role="group"
      aria-label={label ?? t("ui.tasks.chapterSpine.chaptersLabel")}
      tabIndex={0}
      onKeyDown={history ? scrollHistoryOnArrow : undefined}
    >
      {history && (
        <EarlierCell
          earlier={history}
          reveal={() => {
            trackRef.current?.scrollTo({ left: 0, behavior: "instant" });
          }}
        />
      )}
      {chapters.map((chapter, index) => (
        <ChapterSpineCell
          key={chapter.number ?? "outcome"}
          chapter={chapter}
          first={!history && index === 0}
        />
      ))}
    </div>
  );
  if (!history) return track;

  return (
    <Collapsible>
      {track}
      <CollapsiblePanel keepMounted>
        <ol
          className={styles.earlier}
          role="list"
          aria-label={t("ui.tasks.chapterSpine.earlierLabel")}
          tabIndex={0}
        >
          {history.chapters.map((chapter) => (
            <li key={chapter.number}>
              <ChapterMark state={chapter.state} />
              <span className={styles.mono}>{chapter.number}</span>
              <span className={styles.earlierHeadline}>{chapter.headline}</span>
              <span className={styles.mono}>{chapter.when}</span>
            </li>
          ))}
        </ol>
      </CollapsiblePanel>
    </Collapsible>
  );
}

function ChapterClock({
  started,
  lastChangedAt,
}: NonNullable<ChapterSpineChapter["timing"]>) {
  const t = useTranslations();
  const validTimestamp = Number.isFinite(lastChangedAt);
  const minutes = useElapsedMinutes(validTimestamp ? lastChangedAt : undefined);
  if (!validTimestamp) return null;
  return (
    <p className={styles.clock}>
      {t("ui.tasks.chapterSpine.clock", { started, minutes })}
    </p>
  );
}

function ChapterCounts({
  checks,
  files,
  notes,
}: NonNullable<ChapterSpineChapter["counts"]>) {
  const t = useTranslations();
  const b = (chunks: ReactNode) => <b className={styles.mono}>{chunks}</b>;
  return (
    <p className={styles.counts}>
      {checks !== undefined && (
        <span>
          {t.rich("ui.tasks.chapterSpine.checksCount", { count: checks, b })}
        </span>
      )}
      {files !== undefined && (
        <span>
          {t.rich("ui.tasks.chapterSpine.filesCount", { count: files, b })}
        </span>
      )}
      {notes !== undefined && (
        <span>
          {t.rich("ui.tasks.chapterSpine.notesCount", { count: notes, b })}
        </span>
      )}
    </p>
  );
}

function Down({ chapters }: Pick<ChapterSpineProps, "chapters">) {
  const t = useTranslations();
  return (
    <ol className={styles.down} role="list">
      {[...chapters]
        .reverse()
        .map(
          ({ number, headline, when, state, counts, timing, event }, index) => (
            <li
              key={number ?? "outcome"}
              data-current={index === 0 || undefined}
            >
              <span className={styles.dot}>
                <ChapterMark state={state} />
              </span>
              <p className={styles.downHeadline}>
                {number !== undefined && (
                  <span className={styles.mono}>{number} </span>
                )}
                {headline}
                {state === "live" && (
                  <>
                    <span className={styles.nowSeparator}> </span>
                    <strong className={styles.now}>
                      {t("ui.tasks.chapterSpine.now")}
                    </strong>
                  </>
                )}
                {state === "failed" && (
                  <>
                    <span className={styles.nowSeparator}> </span>
                    <strong className={styles.failedLabel}>
                      {t("ui.tasks.chapterSpine.failed")}
                    </strong>
                  </>
                )}
              </p>
              <span className={styles.date}>{when}</span>
              {(counts || event || (timing && state === "live")) && (
                <div className={styles.detail}>
                  {event && (
                    <div className={styles.event}>
                      <ChapterEvent event={event} />
                    </div>
                  )}
                  {counts && <ChapterCounts {...counts} />}
                  {timing && state === "live" && <ChapterClock {...timing} />}
                </div>
              )}
            </li>
          ),
        )}
    </ol>
  );
}

function Sentence({ chapters }: Pick<ChapterSpineProps, "chapters">) {
  const t = useTranslations();
  return (
    <p className={styles.sentence}>
      {chapters.map(({ number, headline, state }, index) => {
        const text = (
          <>
            {number !== undefined && (
              <span className={styles.mono}>{number} </span>
            )}
            {state === "live"
              ? t("ui.tasks.chapterSpine.sentenceLive", { headline })
              : headline}
          </>
        );
        return (
          <Fragment key={number ?? "outcome"}>
            {index > 0 && " · "}
            {state && state !== "closed" ? <strong>{text}</strong> : text}
          </Fragment>
        );
      })}
    </p>
  );
}

export function ChapterSpine({
  chapters,
  variant = "across",
  earlier,
  label,
  className,
  render,
  ...props
}: ChapterSpineProps) {
  const content =
    variant === "down" ? (
      <Down chapters={chapters} />
    ) : variant === "sentence" ? (
      <Sentence chapters={chapters} />
    ) : (
      <Across chapters={chapters} earlier={earlier} label={label} />
    );
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.spine, className),
        "data-variant": variant,
        children: content,
      },
      props,
    ),
    render,
  );
}
