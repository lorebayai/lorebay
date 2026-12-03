"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useLayoutEffect, useRef, type CSSProperties } from "react";
import { cx } from "../../styles/cx";
import { FigureMark, FigureMarks } from "../figure";
import {
  agendaDate,
  calendarDay,
  formatDay,
  isoDay,
  resolveItem,
  timelineChartLabels,
  type ResolvedItem,
  type TimelineChartItem,
  type TimelineChartLabels,
} from "./timeline-chart-data";
import styles from "./timeline-chart.module.css";

export type TimelineChartProps = Omit<
  PartProps<"div">,
  "children" | "className"
> & {
  className?: string;
  name: string;
  items: readonly TimelineChartItem[];
  /** ISO dates. The default window runs from four days before today to 28 days after. */
  today: string;
  from?: string;
  to?: string;
  variant?: "lanes" | "agenda";
  markers?: "owners" | "health";
  /** Number of rows shown in the Agenda, in order of deadline. */
  agendaLimit?: number;
  labels?: Partial<TimelineChartLabels>;
};

export function TimelineChartDraft() {
  return (
    <svg className={styles.draft} viewBox="0 0 56 30" aria-hidden="true">
      <line x1="10.5" x2="10.5" y1="1" y2="29" />
      {[22, 32, 14].map((width, index) => (
        <rect
          key={width}
          x="12"
          y={5 + index * 9}
          width={width}
          height="4"
          rx="2"
        />
      ))}
    </svg>
  );
}

function position(value: number): CSSProperties {
  return { "--timeline-x": `${String(value * 100)}%` } as CSSProperties;
}

function segment(start: number, end: number): CSSProperties {
  return {
    ...position(start),
    "--timeline-width": `${String(Math.max(0, end - start) * 100)}%`,
  } as CSSProperties;
}

function fitDateLabel(
  track: HTMLDivElement,
  mark: HTMLSpanElement,
  label: HTMLSpanElement,
  text: HTMLSpanElement,
) {
  const plot = track.getBoundingClientRect();
  const endpoint = mark.getBoundingClientRect();
  const computed = getComputedStyle(label);
  const length = (property: string) =>
    Number.parseFloat(computed.getPropertyValue(property));
  const padding = length("--timeline-date-padding");
  const width = text.getBoundingClientRect().width + padding * 2;
  const beforeWidth =
    width + length("--timeline-date-padding-before") - padding;
  // A date may overhang the plot by 1px, so subpixel widths don't flip it.
  const afterFits =
    plot.right + 1 - endpoint.right >=
    width + length("--timeline-date-gap-after");
  const beforeFits =
    endpoint.left - plot.left >=
    beforeWidth + length("--timeline-date-gap-before");
  const placement = afterFits ? "after" : beforeFits ? "before" : "above";

  label.style.setProperty("--timeline-mark-end", `${String(endpoint.width)}px`);
  if (placement === "above") {
    const gap = length("--timeline-date-gap-above");
    const room =
      label.getBoundingClientRect().height +
      gap +
      (endpoint.height - plot.height) / 2;
    label.style.setProperty("--timeline-date-width", `${String(width)}px`);
    label.style.setProperty(
      "--timeline-mark-height",
      `${String(endpoint.height)}px`,
    );
    track.style.setProperty(
      "--timeline-date-room",
      `${String(Math.max(0, room))}px`,
    );
  }
  label.dataset.placement = placement;
}

function TimelineLane({
  entry,
  today,
  from,
  to,
  at,
  markers,
  text,
}: {
  text: TimelineChartLabels;
  entry: ResolvedItem;
  today: number;
  from: number;
  to: number;
  at: (day: number) => number;
  markers: NonNullable<TimelineChartProps["markers"]>;
}) {
  const { item, due, date, relative, overdue, ends, owner } = entry;
  const track = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLSpanElement>(null);
  const label = useRef<HTMLSpanElement>(null);
  const labelText = useRef<HTMLSpanElement>(null);
  const anchor = at(due);
  const now = at(today);
  const firstDay =
    item.kind === "span" && item.start ? calendarDay(item.start) : from;
  const isPoint = item.kind === "point";
  const isWeekly = item.kind === "weekly";
  const showHealth = markers === "health" && !isPoint;
  const markShape = showHealth ? "dot" : (item.owner?.shape ?? "round");

  useLayoutEffect(() => {
    const trackElement = track.current;
    const markElement = mark.current;
    const labelElement = label.current;
    const textElement = labelText.current;
    if (!trackElement || !markElement || !labelElement || !textElement) return;

    const fitDate = () => {
      fitDateLabel(trackElement, markElement, labelElement, textElement);
    };

    const observer = new ResizeObserver(fitDate);
    observer.observe(trackElement);
    observer.observe(markElement);
    observer.observe(labelElement);
    fitDate();
    return () => {
      observer.disconnect();
    };
  }, [anchor, date, overdue]);

  const context = item.context ? `${item.label} · ${item.context}` : item.label;
  const upcoming = ends.filter((day) => day >= today);
  const tooltipLabel = isWeekly
    ? upcoming.length
      ? `${context} · ${text.ends(upcoming.map(formatDay).join(", "))}`
      : context
    : `${context} · ${owner}`;
  const period = isWeekly
    ? upcoming.length
      ? `${text.nextPeriodEnds} `
      : `${text.lastPeriodEnded} `
    : "";
  const detail = `${period}${date} · ${relative}`;

  return (
    <FigureMark
      className={styles.lane}
      value={item.id}
      label={tooltipLabel}
      detail={detail}
      aria-description={
        [item.state?.label, isWeekly ? owner : undefined]
          .filter(Boolean)
          .join(", ") || undefined
      }
    >
      <div className={styles.label}>
        <p className={styles.name}>
          {item.label}
          {item.context && <span> · {item.context}</span>}
        </p>
        {(item.state || isWeekly) && (
          <div className={styles.meta}>
            {item.state?.content}
            {isWeekly && (
              <span className={styles.repeats}>{text.everyWeek}</span>
            )}
          </div>
        )}
      </div>
      <div className={styles.track} ref={track} aria-hidden="true">
        {item.kind === "span" && (
          <span
            className={styles.bar}
            data-clipped={!item.start || firstDay < from || undefined}
            style={segment(at(firstDay), anchor)}
          />
        )}
        {overdue && (
          <>
            <span className={styles.overrun} style={segment(anchor, now)} />
            <span
              className={styles.overdue}
              style={position(now)}
              data-before={now > 0.65 || undefined}
            >
              {relative}
            </span>
          </>
        )}
        {isWeekly && (
          <>
            <span className={styles.rail} />
            {ends
              .filter((day) => day >= from && day <= to)
              .map((day) => (
                <span
                  className={styles.period}
                  key={day}
                  style={position(at(day))}
                />
              ))}
          </>
        )}
        <span
          className={styles.end}
          data-shape={markShape}
          ref={mark}
          data-figure-anchor=""
          style={position(anchor)}
        >
          {showHealth ? (
            <span
              className={styles.health}
              data-health={item.state?.health ?? "neutral"}
            />
          ) : (
            (item.owner?.mark ?? <span className={styles.unowned} />)
          )}
        </span>
        {!overdue && (
          <span
            className={styles.date}
            ref={label}
            style={position(anchor)}
            data-shape={markShape}
          >
            <span ref={labelText}>{date}</span>
          </span>
        )}
      </div>
    </FigureMark>
  );
}

function TimelineLanes({
  items,
  name,
  today,
  from,
  to,
  markers,
  text,
}: {
  text: TimelineChartLabels;
  items: readonly ResolvedItem[];
  name: string;
  today: number;
  from: number;
  to: number;
  markers: NonNullable<TimelineChartProps["markers"]>;
}) {
  const span = Math.max(1, to - from);
  const at = (day: number) => Math.min(1, Math.max(0, (day - from) / span));
  const now = at(today);
  const first = today + Math.ceil((from - today) / 7) * 7;
  const weeks = Array.from(
    { length: Math.max(0, Math.floor((to - first) / 7) + 1) },
    (_, index) => first + index * 7,
  );
  const todayInWindow = today >= from && today <= to;

  return (
    <div className={styles.lanes}>
      <div className={styles.plotBackground} aria-hidden="true">
        <span className={styles.past} style={position(now)} />
        {weeks
          .filter((week) => week !== today)
          .map((week) => (
            <span
              key={week}
              className={styles.gridline}
              style={position(at(week))}
            />
          ))}
        {todayInWindow && (
          <>
            <span className={styles.todayLine} style={position(now)} />
            <span
              className={styles.todayLabel}
              data-before={now > 0.8 || undefined}
              style={position(now)}
            >
              {text.today}
            </span>
          </>
        )}
      </div>
      <FigureMarks name={name} className={styles.marks}>
        {items.map((entry) => (
          <TimelineLane
            key={entry.item.id}
            entry={entry}
            today={today}
            from={from}
            to={to}
            at={at}
            markers={markers}
            text={text}
          />
        ))}
      </FigureMarks>
      <div className={styles.axis} aria-hidden="true">
        {weeks.map((week, index) => {
          const x = at(week);
          return (
            <span
              key={week}
              className={styles.axisLabel}
              data-align={x < 0.04 ? "start" : x > 0.96 ? "end" : undefined}
              data-today={week === today || undefined}
              data-odd={index % 2 === 1 || undefined}
              style={position(x)}
            >
              {formatDay(week)}
            </span>
          );
        })}
      </div>
    </div>
  );
}

function TimelineAgenda({
  items,
  name,
  today,
  limit,
  text,
}: {
  items: readonly ResolvedItem[];
  name: string;
  today: number;
  limit?: number;
  text: TimelineChartLabels;
}) {
  const timeOf = ({ item }: ResolvedItem) =>
    item.kind === "point" ? item.time : "24:00";
  const ordered = [...items].sort(
    (a, b) => a.due - b.due || timeOf(a).localeCompare(timeOf(b)),
  );
  const rows =
    limit === undefined ? ordered : ordered.slice(0, Math.max(0, limit));

  return (
    <ul className={styles.agenda} aria-label={name} role="list">
      {rows.map(({ item, due, relative, owner }) => {
        const tile = agendaDate(due, today);
        const isWeekly = item.kind === "weekly";
        const when =
          item.kind === "point"
            ? text.by(due === today ? relative : formatDay(due), item.time)
            : `${relative}${isWeekly ? `, ${text.thenWeekly}` : ""}`;
        return (
          <li className={styles.agendaRow} key={item.id}>
            <time
              dateTime={isoDay(due)}
              className={styles.dateTile}
              data-overdue={(due < today && !isWeekly) || undefined}
              aria-label={formatDay(due)}
            >
              <small>{tile.top}</small>
              <b>{tile.bottom}</b>
            </time>
            <div className={styles.agendaCopy}>
              <p>
                {item.label}
                {isWeekly && <span> · {text.periodEnds}</span>}
              </p>
              <p className={styles.agendaMeta}>
                {[item.context, item.owner?.agendaLabel ?? owner, when]
                  .filter(Boolean)
                  .map((part) => (
                    <span key={part}>{part}</span>
                  ))}
              </p>
            </div>
            {item.state && (
              <div className={styles.agendaState}>{item.state.content}</div>
            )}
          </li>
        );
      })}
    </ul>
  );
}

export function TimelineChart({
  name,
  items,
  today,
  from,
  to,
  variant = "lanes",
  markers = "owners",
  agendaLimit,
  labels,
  className,
  render,
  ...props
}: TimelineChartProps) {
  const text = { ...timelineChartLabels, ...labels };
  const day = calendarDay(today);
  const entries = items.map((item) => resolveItem(item, day, text));
  return renderElement(
    "div",
    mergeProps(
      {
        className: cx(styles.chart, className),
        "data-variant": variant,
        children: !entries.length ? (
          <div role="img" aria-label={text.empty(name)}>
            <TimelineChartDraft />
          </div>
        ) : variant === "agenda" ? (
          <TimelineAgenda
            name={name}
            items={entries}
            today={day}
            limit={agendaLimit}
            text={text}
          />
        ) : (
          <TimelineLanes
            name={name}
            items={entries}
            today={day}
            from={from === undefined ? day - 4 : calendarDay(from)}
            to={to === undefined ? day + 28 : calendarDay(to)}
            markers={markers}
            text={text}
          />
        ),
      },
      props,
    ),
    render,
  );
}
