"use client";

import { ChevronDown, CircleCheck, CircleDashed, CircleX } from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { StateChip, type StateChipTone } from "../../primitives/state-chip";
import {
  Figure,
  FigureMark,
  FigureMarks,
  type FigureProps,
  type FigureTableData,
} from "../figure";
import styles from "./period-grid.module.css";

const checkStates = [
  "passed",
  "says",
  "failed",
  "unchecked",
  "missing",
] as const;

export type PeriodGridCheckState = (typeof checkStates)[number];

export interface PeriodGridCheck {
  id: string;
  label: string;
}

const weekTones = {
  held: "on",
  failed: "off",
  open: "info",
  missing: "neutral",
} satisfies Record<string, StateChipTone>;

export type PeriodGridWeekState = keyof typeof weekTones;

export interface PeriodGridLabels {
  checks: Record<PeriodGridCheckState, string>;
  weeks: Record<PeriodGridWeekState, string>;
  week: (week: string) => string;
  checkInWeek: (check: string, week: string) => string;
  passed: (passed: number, total: number, current: boolean) => string;
  noUpdate: (agent?: string) => string;
  current: string;
  showEarlier: (weeks: number) => string;
  hideEarlier: string;
  caption: string;
  columns: { week: string; state: string };
}

export const periodGridLabels: PeriodGridLabels = {
  checks: {
    passed: "Passed",
    says: "Claimed pass",
    failed: "Failed",
    unchecked: "Not checked",
    missing: "Update missing",
  },
  weeks: {
    held: "Held",
    failed: "Failed",
    open: "Open",
    missing: "Update missing",
  },
  week: (week) => `Week of ${week}`,
  checkInWeek: (check, week) => `${check} · week of ${week}`,
  passed: (passed, total, current) =>
    `${String(passed)} of ${String(total)} checks${current ? " so far" : ""}`,
  noUpdate: (agent) => `No update from ${agent || "the agent"}`,
  current: "This week",
  showEarlier: (weeks) =>
    `Show ${String(weeks)} earlier ${weeks === 1 ? "week" : "weeks"}`,
  hideEarlier: "Hide earlier weeks",
  caption: "Each week and its checks",
  columns: { week: "Week", state: "State" },
};

export interface PeriodGridWeek {
  id: string;
  label: string;
  month: string;
  day: string;
  state: PeriodGridWeekState;
  checks: Readonly<Partial<Record<string, PeriodGridCheckState>>>;
  note?: string;
  subtitle?: string;
}

type IndicatorSize = "sm" | "lg";

export type PeriodGridProps = Omit<FigureProps, "children" | "table"> & {
  checks: readonly PeriodGridCheck[];
  /** Weeks in chronological order, oldest first. */
  weeks: readonly PeriodGridWeek[];
  variant?: "grid" | "list" | "phone";
  /** Most recent columns for the grid, or weeks shown before the list disclosure. */
  limit?: number;
  agent?: string;
  renderCheck?: (state: PeriodGridCheckState, size: IndicatorSize) => ReactNode;
  renderWeekState?: (state: PeriodGridWeekState) => ReactNode;
  labels?: Partial<PeriodGridLabels>;
};

function statusOf(week: PeriodGridWeek, id: string): PeriodGridCheckState {
  const state = Object.hasOwn(week.checks, id) ? week.checks[id] : undefined;
  return state ?? (week.state === "missing" ? "missing" : "unchecked");
}

function markId(week: PeriodGridWeek, check: PeriodGridCheck) {
  return `${String(week.id.length)}:${week.id}${check.id}`;
}

function tableData(
  checks: PeriodGridProps["checks"],
  newest: readonly PeriodGridWeek[],
  text: PeriodGridLabels,
): FigureTableData {
  return {
    caption: text.caption,
    columns: [
      { id: "week", label: text.columns.week },
      { id: "state", label: text.columns.state },
      ...checks.map(({ id, label }) => ({ id: `check:${id}`, label })),
    ],
    rows: newest.map((week) => ({
      id: week.id,
      cells: {
        week: week.label,
        state: [text.weeks[week.state], week.note].filter(Boolean).join(" · "),
        ...Object.fromEntries(
          checks.map(({ id }) => [
            `check:${id}`,
            text.checks[statusOf(week, id)],
          ]),
        ),
      },
    })),
  };
}

const glyphs: Partial<Record<PeriodGridCheckState, typeof CircleCheck>> = {
  passed: CircleCheck,
  failed: CircleX,
  missing: CircleDashed,
};

function CheckIndicator({
  state,
  size,
  renderCheck,
}: {
  state: PeriodGridCheckState;
  size: IndicatorSize;
  renderCheck: PeriodGridProps["renderCheck"];
}) {
  const custom = renderCheck?.(state, size);
  const glyph = glyphs[state];
  return (
    custom ?? (
      <span className={styles.indicator} data-state={state} data-size={size}>
        {glyph ? <Icon icon={glyph} /> : <span className={styles.dot} />}
      </span>
    )
  );
}

type WeeksProps = Pick<
  PeriodGridProps,
  "name" | "checks" | "weeks" | "renderCheck"
> & { text: PeriodGridLabels };

function ChecksByWeek({ name, checks, weeks, renderCheck, text }: WeeksProps) {
  const host = useRef<HTMLDivElement>(null);
  const focusBeforeResize = useRef<HTMLElement | null>(null);
  const [available, setAvailable] = useState<number>();
  const visible = weeks.slice(
    -Math.min(weeks.length, available ?? weeks.length),
  );
  const latest = visible.at(-1);
  const lastCheck = checks.at(-1);
  const used = new Set(
    weeks.flatMap((week) => checks.map(({ id }) => statusOf(week, id))),
  );

  useLayoutEffect(() => {
    const element = host.current;
    if (!element) return;
    const measure = () => {
      if (!element.clientWidth) return;
      const style = getComputedStyle(element);
      const labelWidth = Number.parseFloat(
        style.getPropertyValue("--period-grid-label-width"),
      );
      const minWeek = Number.parseFloat(
        style.getPropertyValue("--period-grid-week-min-width"),
      );
      const gap = Number.parseFloat(style.columnGap);
      const focused = element.ownerDocument.activeElement;
      focusBeforeResize.current =
        focused instanceof HTMLElement &&
        focused.hasAttribute("data-period-check") &&
        element.contains(focused)
          ? focused
          : null;
      setAvailable(
        Math.max(
          3,
          Math.floor((element.clientWidth - labelWidth) / (minWeek + gap)),
        ),
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);

  useLayoutEffect(() => {
    const focused = focusBeforeResize.current;
    focusBeforeResize.current = null;
    const element = host.current;
    const check = focused?.dataset.periodCheck;
    if (
      !element ||
      check === undefined ||
      focused?.isConnected ||
      element.ownerDocument.activeElement !== element.ownerDocument.body
    )
      return;
    // Narrow grids drop the oldest weeks, so the first surviving week is nearest.
    element
      .querySelector<HTMLElement>(`[data-period-check="${CSS.escape(check)}"]`)
      ?.focus({ preventScroll: true });
  }, [available]);

  return (
    <div className={styles.gridContent}>
      <FigureMarks
        ref={host}
        name={name}
        initialMark={
          latest && lastCheck ? markId(latest, lastCheck) : undefined
        }
        className={styles.grid}
        data-empty={visible.length === 0 || undefined}
        data-no-checks={checks.length === 0 || undefined}
        style={
          {
            "--period-columns": visible.length,
            "--period-rows": checks.length,
          } as CSSProperties
        }
      >
        {visible.map((week, column) => (
          <Fragment key={week.id}>
            {week.state === "open" && (
              <span
                className={styles.current}
                style={{ gridColumn: column + 2 }}
                aria-hidden="true"
              />
            )}
            <span
              className={styles.date}
              style={{ gridColumn: column + 2 }}
              data-current={week.state === "open" || undefined}
              aria-hidden="true"
            >
              <small>
                {week.month !== visible[column - 1]?.month ? week.month : ""}
              </small>
              <b>{week.day}</b>
            </span>
          </Fragment>
        ))}
        {checks.map((check, row) => (
          <Fragment key={check.id}>
            <span className={styles.label} style={{ gridRow: row + 2 }}>
              {check.label}
            </span>
            {visible.map((week, column) => {
              const state = statusOf(week, check.id);
              const label = text.checkInWeek(check.label, week.label);
              const note = state !== "passed" ? week.note : undefined;
              return (
                <FigureMark
                  key={week.id}
                  value={markId(week, check)}
                  data-period-check={check.id}
                  label={note ? `${label} · ${note}` : label}
                  detail={text.checks[state]}
                  aria-current={week.state === "open" ? "true" : undefined}
                  className={styles.cell}
                  style={{ gridColumn: column + 2, gridRow: row + 2 }}
                >
                  <span
                    className={styles.anchor}
                    data-figure-anchor=""
                    aria-hidden="true"
                  >
                    <CheckIndicator
                      state={state}
                      size="lg"
                      renderCheck={renderCheck}
                    />
                  </span>
                </FigureMark>
              );
            })}
          </Fragment>
        ))}
      </FigureMarks>
      {used.size > 0 && (
        <p className={styles.legend} aria-hidden="true">
          {checkStates
            .filter((state) => used.has(state))
            .map((state) => (
              <span key={state}>
                <CheckIndicator
                  state={state}
                  size="sm"
                  renderCheck={renderCheck}
                />
                {text.checks[state]}
              </span>
            ))}
        </p>
      )}
    </div>
  );
}

function WeekList({
  name,
  checks,
  weeks,
  limit,
  agent,
  renderCheck,
  renderWeekState,
  text,
}: WeeksProps &
  Pick<PeriodGridProps, "agent" | "renderWeekState"> & { limit: number }) {
  function row(week: PeriodGridWeek) {
    const states = checks.map(({ id }) => statusOf(week, id));
    const passed = states.filter((state) => state === "passed").length;
    const label = text.weeks[week.state];
    const tone = weekTones[week.state];
    const current = week.state === "open";
    const count = text.passed(passed, checks.length, current);
    const detail =
      week.state === "missing"
        ? week.note || text.noUpdate(agent)
        : [count, week.note].filter(Boolean).join(" · ");

    return (
      <li key={week.id} className={styles.row} data-state={week.state}>
        <div className={styles.rowName}>
          <b>{text.week(week.label)}</b>
          {current && <small>{week.subtitle ?? text.current}</small>}
        </div>
        <div className={styles.rowLine}>
          {checks.length > 0 && (
            <span
              className={styles.pips}
              role="img"
              aria-label={checks
                .map(
                  ({ id, label }) =>
                    `${label}: ${text.checks[statusOf(week, id)]}`,
                )
                .join(", ")}
            >
              {checks.map(({ id }) => (
                <span key={id} aria-hidden="true">
                  <CheckIndicator
                    state={statusOf(week, id)}
                    size="sm"
                    renderCheck={renderCheck}
                  />
                </span>
              ))}
            </span>
          )}
          <span className={styles.count}>{detail}</span>
        </div>
        <span className={styles.chip}>
          {renderWeekState?.(week.state) ?? (
            <StateChip tone={tone}>{label}</StateChip>
          )}
        </span>
      </li>
    );
  }

  const earlier = weeks.slice(limit);
  return (
    <div className={styles.listContent} role="group" aria-label={name}>
      <ul className={styles.list} role="list">
        {weeks.slice(0, limit).map(row)}
      </ul>
      {earlier.length > 0 && (
        <details className={styles.earlier}>
          <summary>
            <Icon icon={ChevronDown} className={styles.chevron} />
            <span className={styles.show}>
              {text.showEarlier(earlier.length)}
            </span>
            <span className={styles.hide}>{text.hideEarlier}</span>
          </summary>
          <ul className={styles.list} role="list">
            {earlier.map(row)}
          </ul>
        </details>
      )}
    </div>
  );
}

export function PeriodGrid({
  name,
  checks,
  weeks,
  variant = "grid",
  limit,
  agent,
  renderCheck,
  renderWeekState,
  labels,
  ...figureProps
}: PeriodGridProps) {
  const text = { ...periodGridLabels, ...labels };
  const newest = [...weeks].reverse();
  return (
    <Figure
      {...figureProps}
      name={name}
      table={tableData(checks, newest, text)}
    >
      {variant === "grid" ? (
        <ChecksByWeek
          name={name}
          checks={checks}
          weeks={
            limit === undefined
              ? weeks
              : weeks.slice(Math.max(0, weeks.length - limit))
          }
          renderCheck={renderCheck}
          text={text}
        />
      ) : (
        <WeekList
          name={name}
          checks={checks}
          weeks={newest}
          limit={Math.max(0, limit ?? (variant === "phone" ? 3 : 4))}
          agent={agent}
          renderCheck={renderCheck}
          renderWeekState={renderWeekState}
          text={text}
        />
      )}
    </Figure>
  );
}
