"use client";

import { useLocale } from "#translator";
import { Pause, Repeat } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
} from "react";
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

function monthTicks(from: number, to: number, locale: string) {
  const start = new Date(from * millisecondsPerDay);
  const cursor = new Date(
    Date.UTC(start.getUTCFullYear(), start.getUTCMonth(), 1),
  );
  const all: { day: number; label: string }[] = [];
  const monthFmt = formats(locale, "UTC");
  while (cursor.getTime() / millisecondsPerDay <= to) {
    const day = cursor.getTime() / millisecondsPerDay;
    if (day >= from) {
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
      <span dir="auto">{word.text}</span>
    </span>
  );
}

function fitRowMeta(track: HTMLDivElement) {
  const meta = track.querySelector<HTMLElement>("[data-meta]");
  const shape = track.querySelector<HTMLElement>("[data-shape]");
  if (!meta || !shape) return;
  const trackRect = track.getBoundingClientRect();
  const endAttr = meta.dataset.endX;
  const startAttr = meta.dataset.startX;
  const isPoint = meta.dataset.point !== undefined;
  const endPx =
    endAttr !== undefined
      ? trackRect.left + Number(endAttr) * trackRect.width
      : shape.getBoundingClientRect().right;
  const startPx =
    startAttr !== undefined
      ? trackRect.left + Number(startAttr) * trackRect.width
      : shape.getBoundingClientRect().left;
  const metaWidth = meta.getBoundingClientRect().width;
  const gap = isPoint ? 12 : 8;
  const afterRoom = trackRect.right - endPx - gap;
  const beforeRoom = startPx - trackRect.left - gap;
  const placement =
    afterRoom >= metaWidth
      ? "after"
      : beforeRoom >= metaWidth
        ? "before"
        : "above";
  meta.dataset.placement = placement;
  track.dataset.metaPlacement = placement;
  if (placement === "after") {
    meta.style.setProperty(
      "--timeline-x",
      `${String(Number(endAttr ?? 0) * 100)}%`,
    );
  } else if (placement === "before") {
    meta.style.setProperty(
      "--timeline-x",
      `${String(Number(startAttr ?? 0) * 100)}%`,
    );
  } else {
    const targetLeft = startPx - trackRect.left;
    const clampedLeft =
      metaWidth >= trackRect.width
        ? 0
        : Math.max(0, Math.min(trackRect.width - metaWidth, targetLeft));
    meta.style.setProperty("--timeline-x", `${String(clampedLeft)}px`);
  }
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
  const listRef = useRef<HTMLUListElement>(null);
  const windowFrom = Math.min(from, today);
  const windowTo = Math.max(to, today);
  const span = Math.max(1, windowTo - windowFrom);
  const at = (day: number) =>
    Math.min(1, Math.max(0, (day - windowFrom) / span));
  const now = at(today);
  const months = monthTicks(windowFrom, windowTo, locale);
  const todayInWindow = today >= windowFrom && today <= windowTo;

  useLayoutEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const tracks = Array.from(
      list.querySelectorAll<HTMLDivElement>("[data-row-track]"),
    );
    const measure = () => {
      for (const track of tracks) fitRowMeta(track);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(list);
    for (const track of tracks) {
      const meta = track.querySelector("[data-meta]");
      if (meta) observer.observe(meta);
    }
    measure();
    return () => {
      observer.disconnect();
    };
  }, [items, windowFrom, windowTo]);

  return (
    <div className={styles.rowsSheet} role="region" aria-label={name}>
      <div className={styles.rowsHeader} aria-hidden="true">
        <div />
        <div className={styles.rowsAxis} dir="ltr">
          {todayInWindow && (
            <div className={styles.rowsTodayBand}>
              <span
                className={styles.rowsTodayLabel}
                data-before={now > 0.85 || undefined}
                style={position(now)}
              >
                {text.today}
              </span>
            </div>
          )}
          <div className={styles.rowsMonths}>
            {months.map((month) => (
              <span
                key={month.day}
                className={styles.rowsMonth}
                style={position(at(month.day))}
              >
                {month.label}
              </span>
            ))}
          </div>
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
        <ul ref={listRef} className={styles.rowsList} role="list">
          {items.map((entry) => {
            const { item, due, date, relative, overdue, periodDescriptions } =
              entry;
            const isRecurring = item.kind === "recurring";
            const isUndated = item.kind === "undated";
            const isSpan = item.kind === "span";
            const startDay =
              isSpan && item.start ? calendarDay(item.start) : undefined;
            const validStart =
              startDay !== undefined &&
              Number.isFinite(startDay) &&
              startDay <= due;
            const isSpanBar = isSpan && validStart && startDay < due;
            const danger =
              !item.finished && (item.state?.health === "danger" || overdue);
            const dueX = isUndated || isRecurring ? 0 : at(due);
            const startX = isSpanBar ? at(startDay) : dueX;
            const endAnchor = overdue ? now : dueX;
            const stateLabel = item.state?.label;
            const wordShowsState =
              Boolean(stateLabel) &&
              Boolean(item.words?.some((word) => word.text === stateLabel));
            const healthSuffix =
              !item.finished &&
              item.state?.health === "danger" &&
              stateLabel &&
              !wordShowsState
                ? `, ${stateLabel}`
                : "";
            const barLabel = isSpan
              ? isSpanBar
                ? `${text.fromTo(formatDay(startDay, locale), formatDay(due, locale))}${healthSuffix}`
                : `${text.dueOn(formatDay(due, locale))}${healthSuffix}`
              : undefined;
            const periods = isRecurring ? item.periods.slice(-8) : [];
            const periodLabel = isRecurring
              ? [item.summary, periodDescriptions].filter(Boolean).join(" · ")
              : "";

            return (
              <li key={item.id} className={styles.rowsListItem}>
                <RowShell item={item} className={styles.rowsRow}>
                  <div className={styles.rowsNameCell}>
                    <div className={styles.rowsNameGroup}>
                      <span className={styles.rowsName} dir="auto">
                        {item.label}
                      </span>
                      {item.facts && item.facts.length > 0 && (
                        <span className={styles.rowsFacts} dir="auto">
                          {item.facts.join(" · ")}
                        </span>
                      )}
                    </div>
                    <div className={styles.rowsBeside}>
                      {isRecurring ? null : item.beside}
                    </div>
                  </div>
                  <div
                    className={styles.rowsTrack}
                    data-row-track=""
                    data-recurring={isRecurring || undefined}
                    dir="ltr"
                  >
                    {isSpan &&
                      (isSpanBar ? (
                        <span
                          className={styles.rowsBar}
                          data-shape=""
                          data-danger={danger || undefined}
                          role="img"
                          aria-label={barLabel}
                          style={segment(startX, dueX)}
                        />
                      ) : (
                        <span
                          className={styles.rowsMarker}
                          data-shape=""
                          data-danger={danger || undefined}
                          role={item.finished ? undefined : "img"}
                          aria-label={item.finished ? undefined : barLabel}
                          aria-hidden={item.finished || undefined}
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
                        {periods.length > 0 && (
                          <span
                            className={styles.rowsPeriodSquares}
                            role="img"
                            aria-label={periodLabel || undefined}
                          >
                            {periods.map((period) => (
                              <span
                                key={period.id}
                                className={styles.rowsPeriodSquare}
                                data-appearance={period.appearance}
                              />
                            ))}
                          </span>
                        )}
                        <span className={styles.rowsCadence}>
                          {item.cadence}
                        </span>
                        {item.words?.map((word) => (
                          <WordItem key={word.text} word={word} />
                        ))}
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
                        data-meta=""
                        data-placement="after"
                        data-point={!isSpanBar || undefined}
                        data-start-x={String(startX)}
                        data-end-x={String(endAnchor)}
                        style={position(endAnchor)}
                      >
                        {overdue ? (
                          <span className={styles.rowsLate} dir="auto">
                            {item.lateText ?? relative}
                          </span>
                        ) : (
                          <>
                            <span
                              className={styles.rowsDate}
                              dir="auto"
                              aria-hidden={
                                (item.finished && isSpanBar) || undefined
                              }
                            >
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
  text,
}: {
  items: readonly ResolvedItem[];
  name: string;
  text: TimelineChartLabels;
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
        const showBlockedIcon = Boolean(
          item.blocked && primaryWord?.text !== text.blocked,
        );
        const timeLabel =
          timestamp !== undefined
            ? overdue && item.lateText
              ? `${formatDay(due, locale)}, ${item.lateText}`
              : formatDay(due, locale)
            : undefined;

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
                    aria-label={timeLabel}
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
                  {(primaryWord || showBlockedIcon) && (
                    <span className={styles.datesWordGroup}>
                      {showBlockedIcon && (
                        <Icon
                          icon={Pause}
                          className={styles.datesBlockedIcon}
                          label={text.blocked}
                        />
                      )}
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
                    </span>
                  )}
                  {item.facts && item.facts.length > 0 && (
                    <span className={styles.datesFact} dir="auto">
                      {item.facts.join(" · ")}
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
