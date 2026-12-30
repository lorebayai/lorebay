"use client";

import { useLocale } from "#translator";
import { Repeat } from "lucide-react";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import { formats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import {
  calendarDay,
  formatDay,
  isoDay,
  type ResolvedItem,
  type TimelineChartItem,
  type TimelineChartLabels,
  type TimelineChartWord,
} from "./timeline-chart-data";
import styles from "./timeline-chart.module.css";

const millisecondsPerDay = 86_400_000;

function position(value: number): CSSProperties {
  return { "--timeline-x": `${String(value * 100)}%` } as CSSProperties;
}

function segment(start: number, end: number): CSSProperties {
  return {
    ...position(start),
    "--timeline-width": `${String(Math.max(0, end - start) * 100)}%`,
  } as CSSProperties;
}

function monthTicks(from: number, to: number, today: number, locale: string) {
  const start = new Date(from * millisecondsPerDay);
  const cursor = new Date(
    Date.UTC(start.getUTCFullYear(), start.getUTCMonth(), 1),
  );
  const span = Math.max(1, to - from);
  const all: { day: number; label: string }[] = [];
  const monthFmt = formats(locale, "UTC");
  while (cursor.getTime() / millisecondsPerDay <= to) {
    const day = cursor.getTime() / millisecondsPerDay;
    if (day >= from && Math.abs((day - today) / span) > 0.12) {
      all.push({
        day,
        label: monthFmt.dateTime(cursor.getTime(), { month: "short" }),
      });
    }
    cursor.setUTCMonth(cursor.getUTCMonth() + 1);
  }
  const step = Math.max(1, Math.ceil(all.length / 6));
  return all.filter((_, index) => index % step === 0);
}

function openHandler(item: TimelineChartItem) {
  const { onOpen } = item;
  if (!onOpen) return undefined;
  return (event: MouseEvent<HTMLAnchorElement>) => {
    if (
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    ) {
      return;
    }
    event.preventDefault();
    onOpen();
  };
}

function RowShell({
  item,
  className,
  children,
}: {
  item: TimelineChartItem;
  className?: string;
  children: ReactNode;
}) {
  if (item.href) {
    return (
      <a
        href={item.href}
        className={cx(className, styles.rowLink)}
        data-row-id={item.id}
        onClick={openHandler(item)}
      >
        {children}
      </a>
    );
  }
  if (item.onOpen) {
    return (
      <button
        type="button"
        className={cx(className, styles.rowLink)}
        data-row-id={item.id}
        onClick={item.onOpen}
      >
        {children}
      </button>
    );
  }
  return (
    <div className={className} data-row-id={item.id}>
      {children}
    </div>
  );
}

function WordItem({ word }: { word: TimelineChartWord }) {
  return (
    <span className={styles.rowWord} data-tone={word.tone ?? "quiet"}>
      {word.dot !== false &&
      (word.tone === "attention" ||
        word.tone === "danger" ||
        word.tone === "quiet") ? (
        <span
          className={styles.wordDot}
          data-tone={word.tone}
          aria-hidden="true"
        />
      ) : null}
      <span>{word.text}</span>
    </span>
  );
}

export function TimelineRows({
  items,
  name,
  today,
  from,
  to,
  text,
}: {
  items: readonly ResolvedItem[];
  name: string;
  today: number;
  from: number;
  to: number;
  text: TimelineChartLabels;
}) {
  const locale = useLocale();
  const windowFrom = Math.min(from, today);
  const windowTo = Math.max(to, today);
  const span = Math.max(1, windowTo - windowFrom);
  const at = (day: number) =>
    Math.min(1, Math.max(0, (day - windowFrom) / span));
  const now = at(today);
  const months = monthTicks(windowFrom, windowTo, today, locale);
  const todayInWindow = today >= windowFrom && today <= windowTo;

  return (
    <div className={styles.rowsSheet} role="region" aria-label={name}>
      <div className={styles.rowsHeader} aria-hidden="true">
        <div />
        <div className={styles.rowsMonths} dir="ltr">
          {months.map((month) => (
            <span
              key={month.day}
              className={styles.rowsMonth}
              style={position(at(month.day))}
            >
              {month.label}
            </span>
          ))}
          {todayInWindow && (
            <span
              className={styles.rowsTodayLabel}
              data-before={now > 0.85 || undefined}
              style={position(now)}
            >
              {text.today}
            </span>
          )}
        </div>
      </div>
      <div className={styles.rowsBody}>
        {todayInWindow && (
          <div className={styles.rowsTodayTrack} aria-hidden="true">
            <div />
            <div className={styles.rowsTodayPlot} dir="ltr">
              <span className={styles.rowsTodayLine} style={position(now)} />
            </div>
          </div>
        )}
        <ul className={styles.rowsList} role="list">
          {items.map((entry) => {
            const { item, due, date, relative, overdue } = entry;
            const isRecurring = item.kind === "recurring";
            const isUndated = item.kind === "undated";
            const isSpan = item.kind === "span";
            const startDay =
              isSpan && item.start ? calendarDay(item.start) : undefined;
            const validStart =
              startDay !== undefined &&
              Number.isFinite(startDay) &&
              startDay <= due;
            const danger = item.state?.health === "danger" || overdue;
            const dueX = isUndated || isRecurring ? 0 : at(due);
            const startX = validStart ? at(startDay) : dueX;
            const endAnchor = overdue ? now : dueX;
            const flipBefore =
              endAnchor > 0.72 ||
              (!validStart && Boolean(item.words?.length) && dueX > 0.45);
            const barLabel = isSpan
              ? validStart
                ? text.fromTo(
                    formatDay(startDay, locale),
                    formatDay(due, locale),
                  )
                : text.dueOn(formatDay(due, locale))
              : undefined;
            const periods = isRecurring ? item.periods.slice(-8) : [];

            return (
              <li key={item.id} className={styles.rowsListItem}>
                <RowShell item={item} className={styles.rowsRow}>
                  <div className={styles.rowsNameCell}>
                    <span className={styles.rowsName} dir="auto">
                      {item.label}
                    </span>
                    <div className={styles.rowsBeside}>
                      {isRecurring ? null : item.beside}
                    </div>
                  </div>
                  <div className={styles.rowsTrack} dir="ltr">
                    {isSpan &&
                      (validStart ? (
                        <span
                          className={styles.rowsBar}
                          data-danger={danger || undefined}
                          role="img"
                          aria-label={barLabel}
                          style={segment(startX, dueX)}
                        />
                      ) : (
                        <span
                          className={styles.rowsMarker}
                          data-danger={danger || undefined}
                          role="img"
                          aria-label={barLabel}
                          style={position(dueX)}
                        />
                      ))}
                    {isSpan && overdue && (
                      <span
                        className={styles.rowsOverrun}
                        style={segment(dueX, now)}
                        aria-hidden="true"
                      />
                    )}
                    {isRecurring && (
                      <div className={styles.rowsPeriods}>
                        <span
                          className={styles.rowsPeriodSquares}
                          aria-hidden="true"
                        >
                          {periods.map((period) => (
                            <span
                              key={period.id}
                              className={styles.rowsPeriodSquare}
                              data-appearance={period.appearance}
                            />
                          ))}
                        </span>
                        <span className={styles.rowsCadence}>
                          {item.cadence}
                        </span>
                      </div>
                    )}
                    {isUndated && item.words && item.words.length > 0 && (
                      <div className={styles.rowsUndatedWords}>
                        {item.words.map((word) => (
                          <WordItem key={word.text} word={word} />
                        ))}
                      </div>
                    )}
                    {isSpan && (
                      <span
                        className={styles.rowsMeta}
                        data-before={flipBefore || undefined}
                        data-point={!validStart || undefined}
                        style={position(flipBefore ? startX : endAnchor)}
                      >
                        {overdue ? (
                          <span className={styles.rowsLate} dir="auto">
                            {item.lateText ?? relative}
                          </span>
                        ) : (
                          <>
                            <span className={styles.rowsDate} dir="auto">
                              {date}
                            </span>
                            {item.words?.map((word) => (
                              <WordItem key={word.text} word={word} />
                            ))}
                          </>
                        )}
                        {overdue &&
                          item.words?.map((word) => (
                            <WordItem key={word.text} word={word} />
                          ))}
                      </span>
                    )}
                  </div>
                </RowShell>
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}

export function TimelineDates({
  items,
  name,
}: {
  items: readonly ResolvedItem[];
  name: string;
}) {
  const locale = useLocale();
  const fmt = formats(locale, "UTC");

  return (
    <ul className={styles.datesList} aria-label={name} role="list">
      {items.map((entry) => {
        const { item, due, overdue } = entry;
        const isRecurring = item.kind === "recurring";
        const isUndated = item.kind === "undated";
        const timestamp =
          !isRecurring && !isUndated ? due * millisecondsPerDay : undefined;
        const dayNum =
          timestamp !== undefined
            ? new Date(timestamp).getUTCDate()
            : undefined;
        const monthShort =
          timestamp !== undefined
            ? fmt.dateTime(timestamp, { month: "short" })
            : undefined;
        const primaryWord: TimelineChartWord | undefined =
          item.words?.[0] ??
          (overdue && item.lateText
            ? { text: item.lateText, tone: "danger" }
            : isRecurring
              ? { text: item.cadence, tone: "quiet" }
              : undefined);

        return (
          <li key={item.id} className={styles.datesListItem}>
            <RowShell item={item} className={styles.datesRow}>
              <div className={styles.datesDate}>
                {isRecurring ? (
                  <Icon
                    icon={Repeat}
                    className={styles.datesRepeat}
                    aria-hidden="true"
                  />
                ) : timestamp !== undefined ? (
                  <time
                    dateTime={isoDay(due)}
                    className={styles.datesTime}
                    data-overdue={overdue || undefined}
                  >
                    <strong>{dayNum}</strong>
                    <span>{monthShort}</span>
                  </time>
                ) : null}
              </div>
              <div className={styles.datesMain}>
                <div className={styles.datesTop}>
                  <span className={styles.datesTitle} dir="auto">
                    {item.label}
                  </span>
                  {primaryWord && (
                    <span
                      className={styles.datesWord}
                      data-tone={primaryWord.tone ?? "quiet"}
                    >
                      {primaryWord.dot !== false &&
                      (primaryWord.tone === "attention" ||
                        primaryWord.tone === "danger" ||
                        primaryWord.tone === "quiet") ? (
                        <span
                          className={styles.wordDot}
                          data-tone={primaryWord.tone}
                          aria-hidden="true"
                        />
                      ) : null}
                      <span dir="auto">{primaryWord.text}</span>
                    </span>
                  )}
                </div>
                {item.beside && (
                  <div className={styles.datesBeside}>{item.beside}</div>
                )}
              </div>
            </RowShell>
          </li>
        );
      })}
    </ul>
  );
}
