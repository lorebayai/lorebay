"use client";

import { useLocale, useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Repeat } from "lucide-react";
import {
  Fragment,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { formats } from "../../format";
import { Icon } from "../../icon";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import { DotStripGlyph } from "../dot-strip";
import { FigureMark, FigureMarks } from "../figure";
import {
  agendaDate,
  agendaWindow,
  calendarDay,
  formatDay,
  isoDay,
  itemName,
  resolveItem,
  timelineChartLabels,
  type ResolvedItem,
  type TimelineChartItem,
  type TimelineChartLabels,
  type TimelineChartWindow,
} from "./timeline-chart-data";
import { TimelineDates, TimelineRows } from "./timeline-chart-rows";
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
  variant?: "lanes" | "agenda" | "rows" | "dates";
  markers?: "owners" | "health" | "leading";
  /** Number of rows shown in the Agenda, in order of deadline. */
  agendaLimit?: number;
  /** Group Agenda rows by calendar week (ending Sunday), month, later and repeating. Ignores `agendaLimit`. */
  agendaGroups?: boolean;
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

function dateLabelWidth(style: CSSStyleDeclaration, text: HTMLElement) {
  const padding = Number.parseFloat(
    style.getPropertyValue("--timeline-date-padding"),
  );
  return text.getBoundingClientRect().width + padding * 2;
}

function usePlotEnd(
  items: readonly ResolvedItem[],
  from: number,
  lastDay: number,
) {
  const lanes = useRef<HTMLDivElement>(null);
  const [measuredEnd, setMeasuredEnd] = useState(lastDay);

  useLayoutEffect(() => {
    const element = lanes.current;
    const dateClass = styles.date;
    const endClass = styles.end;
    if (!element || !dateClass || !endClass) return;
    const dates = Array.from(
      element.querySelectorAll<HTMLSpanElement>(`.${dateClass}`),
    ).flatMap((label) => {
      const track = label.parentElement;
      const mark = track?.querySelector(`.${endClass}`);
      const text = label.firstElementChild;
      if (!track || !mark || !(text instanceof HTMLElement)) return [];
      return [{ track, mark, label, text, due: Number(label.dataset.due) }];
    });

    const measure = () => {
      let end = lastDay;
      for (const { track, mark, label, text, due } of dates) {
        const width = track.getBoundingClientRect().width;
        const style = getComputedStyle(label);
        const reserve =
          mark.getBoundingClientRect().width / 2 +
          dateLabelWidth(style, text) +
          Number.parseFloat(
            style.getPropertyValue("--timeline-date-gap-after"),
          ) +
          Number.parseFloat(style.getPropertyValue("--space-border"));
        if (width > reserve && due > from) {
          // Keep the remaining fraction of the plot wide enough for the label.
          const span = (due - from) / (1 - reserve / width);
          end = Math.max(end, from + Math.ceil(span));
        }
      }
      setMeasuredEnd(end);
    };

    const observer = new ResizeObserver(measure);
    for (const { track, mark, text } of dates) {
      observer.observe(track);
      observer.observe(mark);
      observer.observe(text);
    }
    measure();
    return () => {
      observer.disconnect();
    };
  }, [items, from, lastDay]);

  return { lanes, plotEnd: Math.max(lastDay, measuredEnd) };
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
  const width = dateLabelWidth(computed, text);
  const beforeWidth =
    width + length("--timeline-date-padding-before") - padding;
  const afterFits =
    plot.right - endpoint.right >= width + length("--timeline-date-gap-after");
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
  const t = useTranslations();
  const locale = useLocale();
  const { list } = formats(locale);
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
  const leading = markers === "leading";
  const showHealth = markers === "health" && !isPoint;
  const markShape = showHealth
    ? "dot"
    : leading
      ? "none"
      : (item.owner?.shape ?? "round");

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
    observer.observe(textElement);
    fitDate();
    return () => {
      observer.disconnect();
    };
  }, [anchor, date, overdue]);

  const name = itemName(item);
  const context = item.context ? `${name} · ${item.context}` : name;
  const upcoming = ends.filter((day) => day >= today);
  const tooltipLabel = isWeekly
    ? upcoming.length
      ? `${context} · ${text.ends(
          list(
            upcoming.map((day) => formatDay(day, locale)),
            "comma",
          ),
        )}`
      : context
    : `${context} · ${owner}`;
  const dated = !isWeekly
    ? date
    : upcoming.length
      ? text.nextPeriodEnds(date)
      : text.lastPeriodEnded(date);
  const detail = `${dated} · ${relative}`;
  const state = item.state?.label;

  return (
    <FigureMark
      className={styles.lane}
      value={item.id}
      label={tooltipLabel}
      detail={leading && state ? `${detail} · ${state}` : detail}
      aria-label={
        leading && state
          ? t("ui.charts.timelineChart.itemDetail", {
              label: tooltipLabel,
              detail,
            })
          : undefined
      }
      aria-description={
        list(
          [state, isWeekly ? owner : undefined].filter(Boolean) as string[],
          "comma",
        ) || undefined
      }
    >
      <div className={styles.label}>
        <p className={styles.name}>
          {leading && (
            <span
              className={styles.health}
              data-health={item.state?.health ?? "neutral"}
              aria-hidden="true"
            />
          )}
          {item.label}
          {item.context && <span> · {item.context}</span>}
        </p>
        {((!leading && item.state) || isWeekly) && (
          <div className={styles.meta}>
            {!leading && item.state?.content}
            {isWeekly && (
              <span className={styles.repeats}>{text.everyWeek}</span>
            )}
          </div>
        )}
      </div>
      <div className={styles.track} ref={track} dir="ltr" aria-hidden="true">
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
          data-zero={leading || undefined}
          style={position(anchor)}
        >
          {!leading &&
            (showHealth ? (
              <span
                className={styles.health}
                data-health={item.state?.health ?? "neutral"}
              />
            ) : (
              (item.owner?.mark ?? <span className={styles.unowned} />)
            ))}
        </span>
        {!overdue && (
          <span
            className={styles.date}
            ref={label}
            style={position(anchor)}
            data-due={due}
            data-shape={markShape}
          >
            <span ref={labelText}>{date}</span>
          </span>
        )}
      </div>
    </FigureMark>
  );
}

function RecurringMark({
  entry,
  leading,
}: {
  entry: ResolvedItem;
  leading: boolean;
}) {
  const t = useTranslations();
  const { item, periodDescriptions } = entry;
  if (item.kind !== "recurring") return null;

  const name = itemName(item);
  const label = item.context ? `${name} · ${item.context}` : name;
  const detail = [item.cadence, item.summary].filter(Boolean).join(" · ");
  const state = item.state?.label;

  return (
    <FigureMark
      className={styles.lane}
      value={item.id}
      label={label}
      detail={leading && state ? `${detail} · ${state}` : detail}
      aria-label={
        leading && state
          ? t("ui.charts.timelineChart.itemDetail", { label, detail })
          : undefined
      }
      aria-description={
        [state, periodDescriptions].filter(Boolean).join(" · ") || undefined
      }
    >
      <div className={styles.label}>
        <p className={styles.name}>
          {leading && (
            <span
              className={styles.health}
              data-health={item.state?.health ?? "neutral"}
              aria-hidden="true"
            />
          )}
          {item.keyLabel && `${item.keyLabel} `}
          <Icon icon={Repeat} className={styles.repeat} />
          {item.label}
          {item.context && <span> · {item.context}</span>}
        </p>
        {!leading && item.state && (
          <div className={styles.meta}>{item.state.content}</div>
        )}
      </div>
      <div className={styles.track} aria-hidden="true">
        {item.periods.length > 0 && (
          <span className={styles.strip} dir="ltr" data-figure-anchor="">
            {item.periods.map(({ id, appearance }) => (
              <DotStripGlyph key={id} appearance={appearance} />
            ))}
          </span>
        )}
        <span
          className={styles.cadence}
          data-figure-anchor={item.periods.length === 0 ? "" : undefined}
        >
          <bdi>{item.cadence}</bdi>
        </span>
      </div>
    </FigureMark>
  );
}

function fitAxisLabels(axis: HTMLDivElement) {
  const plot = axis.getBoundingClientRect();
  const gap = Number.parseFloat(
    getComputedStyle(axis).getPropertyValue("--timeline-axis-gap"),
  );
  const labels = Array.from(axis.children).flatMap((label) => {
    if (!(label instanceof HTMLElement)) return [];
    const { left, right, width } = label.getBoundingClientRect();
    const priority = label.hasAttribute("data-today")
      ? 0
      : label.hasAttribute("data-end")
        ? 1
        : 2;
    return [{ label, left, right, width, priority }];
  });
  labels.sort((a, b) => a.priority - b.priority);

  const visible: { left: number; right: number }[] = [];
  for (const { label, left, right, width } of labels) {
    const fits =
      width > 0 &&
      left >= plot.left &&
      right <= plot.right &&
      visible.every(
        (other) => right + gap <= other.left || left >= other.right + gap,
      );
    label.toggleAttribute("data-visible", fits);
    if (fits) visible.push({ left, right });
  }
}

function TimelineAxis({
  weeks,
  today,
  endTickAfter,
  at,
}: {
  weeks: readonly number[];
  today: number;
  endTickAfter: number;
  at: (day: number) => number;
}) {
  const locale = useLocale();
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const axis = ref.current;
    if (!axis) return;
    const fit = () => {
      fitAxisLabels(axis);
    };
    const observer = new ResizeObserver(fit);
    observer.observe(axis);
    for (const label of axis.children) observer.observe(label);
    fit();
    return () => {
      observer.disconnect();
    };
  }, [weeks, at]);

  return (
    <div className={styles.axis} aria-hidden="true" ref={ref}>
      {weeks.map((week, index) => {
        const x = at(week);
        return (
          <span
            key={week}
            className={styles.axisLabel}
            data-align={
              x < 0.04 ? "start" : x > axisEndThreshold ? "end" : undefined
            }
            data-today={week === today || undefined}
            data-end={week > endTickAfter || undefined}
            data-odd={index % 2 === 1 || undefined}
            style={position(x)}
          >
            {formatDay(week, locale)}
          </span>
        );
      })}
    </div>
  );
}

const axisEndThreshold = 0.96;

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
  const locale = useLocale();
  const dated = items.filter(({ item }) => item.kind !== "recurring");
  const recurring = items.filter(({ item }) => item.kind === "recurring");
  const lastDay = dated.reduce((end, { due }) => Math.max(end, due), to);
  const { lanes, plotEnd } = usePlotEnd(items, from, lastDay);
  const span = Math.max(1, plotEnd - from);
  const at = (day: number) => Math.min(1, Math.max(0, (day - from) / span));
  const now = at(today);
  const first = today + Math.ceil((from - today) / 7) * 7;
  const weeks = Array.from(
    { length: Math.max(0, Math.floor((lastDay - first) / 7) + 1) },
    (_, index) => first + index * 7,
  );
  const endTickAfter = from + Math.max(1, lastDay - from) * axisEndThreshold;
  const todayInWindow = today >= from && today <= lastDay;

  return (
    <>
      {dated.length > 0 && (
        <div className={styles.lanes} ref={lanes}>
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
            {dated.map((entry) => (
              <TimelineLane
                key={entry.item.id}
                entry={entry}
                today={today}
                from={from}
                to={lastDay}
                at={at}
                markers={markers}
                text={text}
              />
            ))}
          </FigureMarks>
          <TimelineAxis
            weeks={weeks}
            today={today}
            endTickAfter={endTickAfter}
            at={at}
          />
        </div>
      )}
      {recurring.length > 0 && (
        <div className={styles.ongoing}>
          <p className={styles.group}>{text.ongoing}</p>
          <FigureMarks
            name={formats(locale).list([name, text.ongoing], "comma")}
            className={styles.marks}
          >
            {recurring.map((entry) => (
              <RecurringMark
                key={entry.item.id}
                entry={entry}
                leading={markers === "leading"}
              />
            ))}
          </FigureMarks>
        </div>
      )}
    </>
  );
}

function TimelineAgenda({
  items,
  name,
  today,
  limit,
  markers,
  agendaGroups,
  text,
}: {
  items: readonly ResolvedItem[];
  name: string;
  today: number;
  limit?: number;
  markers: NonNullable<TimelineChartProps["markers"]>;
  agendaGroups?: boolean;
  text: TimelineChartLabels;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const groupId = useId();
  const leading = markers === "leading";
  const timeOf = ({ item }: ResolvedItem) =>
    item.kind === "point" ? item.time : "24:00";
  const ordered = [...items].sort((a, b) => {
    if (a.due !== b.due) return a.due - b.due;
    const first = timeOf(a);
    const second = timeOf(b);
    return first < second ? -1 : first > second ? 1 : 0;
  });
  const windows: readonly TimelineChartWindow[] = [
    "week",
    "month",
    "later",
    "repeating",
  ];
  const groups = agendaGroups
    ? windows
        .map((window) => ({
          window,
          rows: ordered.filter(
            (entry) => agendaWindow(entry, today) === window,
          ),
        }))
        .filter(({ rows }) => rows.length > 0)
    : [
        {
          window: undefined,
          rows:
            limit === undefined
              ? ordered
              : ordered.slice(0, Math.max(0, limit)),
        },
      ];

  return groups.map(({ window, rows }) => {
    const headingId = window ? `${groupId}-${window}` : undefined;
    return (
      <Fragment key={window ?? name}>
        {window && (
          <p className={styles.group} id={headingId}>
            {text.windows[window]}
          </p>
        )}
        <ul
          className={styles.agenda}
          aria-label={window ? undefined : name}
          aria-labelledby={headingId}
          role="list"
        >
          {rows.map(({ item, due, relative, owner, periodDescriptions }) => {
            const tile = agendaDate(due, today, locale);
            const isWeekly = item.kind === "weekly";
            const isRecurring = item.kind === "recurring";
            const when = isRecurring
              ? item.cadence
              : item.kind === "point"
                ? due === today
                  ? text.todayBy(formats(locale).clockTime(item.time))
                  : text.by(
                      formatDay(due, locale),
                      formats(locale).clockTime(item.time),
                    )
                : isWeekly
                  ? text.thenWeekly(due - today)
                  : relative;
            return (
              <li className={styles.agendaRow} key={item.id}>
                {isRecurring && !item.next ? (
                  <span
                    className={styles.dateTile}
                    data-empty=""
                    aria-hidden="true"
                  />
                ) : (
                  <time
                    dateTime={isoDay(due)}
                    className={styles.dateTile}
                    data-overdue={
                      (due < today && !isWeekly && !isRecurring) || undefined
                    }
                    aria-label={formatDay(due, locale)}
                  >
                    <small>{tile.top}</small>
                    <b>{tile.bottom}</b>
                  </time>
                )}
                <div className={styles.agendaCopy}>
                  <p>
                    {leading && (
                      <span
                        className={styles.health}
                        data-health={item.state?.health ?? "neutral"}
                        aria-hidden="true"
                      />
                    )}
                    {isRecurring && (
                      <>
                        {item.keyLabel && `${item.keyLabel} `}
                        <Icon icon={Repeat} className={styles.repeat} />
                      </>
                    )}
                    {leading && item.state
                      ? t.rich("ui.charts.timelineChart.itemWithState", {
                          label: item.label,
                          state: item.state.label,
                          sr: (chunks) => (
                            <VisuallyHidden>{chunks}</VisuallyHidden>
                          ),
                        })
                      : item.label}
                    {isWeekly && (
                      <span className={styles.agendaSuffix}>
                        {" · "}
                        {text.periodEnds}
                      </span>
                    )}
                  </p>
                  <p className={styles.agendaMeta}>
                    {Object.entries({
                      context: item.context,
                      owner: item.owner?.agendaLabel ?? owner,
                      when,
                    }).map(([field, part]) =>
                      part ? (
                        <span className={styles.agendaPart} key={field}>
                          {part}
                        </span>
                      ) : null,
                    )}
                    {isRecurring && item.periods.length > 0 && (
                      <span className={styles.agendaStrip} aria-hidden="true">
                        <span className={styles.strip} dir="ltr">
                          {item.periods.map(({ id, appearance }) => (
                            <DotStripGlyph key={id} appearance={appearance} />
                          ))}
                        </span>
                      </span>
                    )}
                    {isRecurring && (item.summary || periodDescriptions) && (
                      <VisuallyHidden>
                        {" · "}
                        {[item.summary, periodDescriptions]
                          .filter(Boolean)
                          .join(" · ")}
                      </VisuallyHidden>
                    )}
                  </p>
                </div>
                {!leading && item.state && (
                  <div className={styles.agendaState}>{item.state.content}</div>
                )}
              </li>
            );
          })}
        </ul>
      </Fragment>
    );
  });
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
  agendaGroups,
  labels,
  className,
  render,
  ...props
}: TimelineChartProps) {
  const t = useTranslations();
  const locale = useLocale();
  const text = { ...timelineChartLabels(t), ...labels };
  const day = calendarDay(today);
  const entries = items.map((item) => resolveItem(item, day, text, locale));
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
        ) : variant === "dates" ? (
          <TimelineDates items={entries} name={name} text={text} />
        ) : variant === "rows" ? (
          <TimelineRows
            name={name}
            items={entries}
            today={day}
            from={from === undefined ? day - 4 : calendarDay(from)}
            to={to === undefined ? day + 28 : calendarDay(to)}
            text={text}
          />
        ) : variant === "agenda" ? (
          <TimelineAgenda
            name={name}
            items={entries.filter(({ item }) => item.kind !== "undated")}
            today={day}
            limit={agendaLimit}
            markers={markers}
            agendaGroups={agendaGroups}
            text={text}
          />
        ) : (
          <TimelineLanes
            name={name}
            items={entries.filter(({ item }) => item.kind !== "undated")}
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
