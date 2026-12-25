"use client";

import { useTranslations } from "#translator";
import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import { CircleCheck, CircleDashed, CircleX } from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import type { Translate } from "../../../messages";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { StateChip, type StateChipTone } from "../../primitives/state-chip";
import { cx } from "../../styles/cx";
import {
  Figure,
  FigureMark,
  FigureMarks,
  type FigureProps,
  type FigureTableData,
} from "../figure";
import { TableContent } from "./period-grid-table";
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
  empty: string;
}

export function periodGridLabels(t: Translate): PeriodGridLabels {
  return {
    checks: {
      passed: t("ui.patterns.periodGrid.checkPassed"),
      says: t("ui.patterns.periodGrid.checkSays"),
      failed: t("ui.patterns.periodGrid.checkFailed"),
      unchecked: t("ui.patterns.periodGrid.checkUnchecked"),
      missing: t("ui.patterns.periodGrid.checkMissing"),
    },
    weeks: {
      held: t("ui.patterns.periodGrid.weekHeld"),
      failed: t("ui.patterns.periodGrid.weekFailed"),
      open: t("ui.patterns.periodGrid.weekOpen"),
      missing: t("ui.patterns.periodGrid.weekMissing"),
    },
    week: (week) => t("ui.patterns.periodGrid.week", { week }),
    checkInWeek: (check, week) =>
      t("ui.patterns.periodGrid.checkInWeek", { check, week }),
    passed: (passed, total, current) =>
      current
        ? t("ui.patterns.periodGrid.passedSoFar", {
            passed: String(passed),
            total: String(total),
          })
        : t("ui.patterns.periodGrid.passed", {
            passed: String(passed),
            total: String(total),
          }),
    noUpdate: (agent) =>
      agent
        ? t("ui.patterns.periodGrid.noUpdate", {
            agent: `\u2068${agent}\u2069`,
          })
        : t("ui.patterns.periodGrid.noUpdateAgent"),
    current: t("ui.patterns.periodGrid.current"),
    showEarlier: (weeks) =>
      t("ui.patterns.periodGrid.showEarlier", {
        weeks,
        formatted: String(weeks),
      }),
    hideEarlier: t("ui.patterns.periodGrid.hideEarlier"),
    caption: t("ui.patterns.periodGrid.caption"),
    columns: {
      week: t("ui.patterns.periodGrid.weekColumn"),
      state: t("ui.patterns.periodGrid.stateColumn"),
    },
    empty: t("ui.patterns.periodGrid.empty"),
  };
}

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

export interface PeriodGridColumn {
  id: string;
  label: string;
  /** Words under the label, such as "since Nov 17". */
  note?: string;
  current?: boolean;
  /** Adjacent quiet columns fold into one when `fold` is given. */
  quiet?: boolean;
}

export interface PeriodGridCell {
  mark?: PeriodGridCheckState;
  /** Lines of words; the first follows the mark. */
  lines?: readonly string[];
  /** Caller-drawn content after the lines. */
  content?: ReactNode;
  /** Sets the cell in heavier type. */
  alert?: boolean;
}

export interface PeriodGridRow {
  id: string;
  label: string;
  /** Sets the label as an eyebrow. */
  eyebrow?: boolean;
  /** Cells by column id. */
  cells: Readonly<Partial<Record<string, PeriodGridCell>>>;
}

export interface PeriodGridFold {
  label: string;
  /** Read after the label, such as "7 periods, all held". */
  description: string;
  /** Cells by row id. */
  cells: Readonly<Partial<Record<string, PeriodGridCell>>>;
}

type PeriodGridBase = Omit<FigureProps, "children" | "table"> & {
  renderCheck?: (state: PeriodGridCheckState, size: IndicatorSize) => ReactNode;
  labels?: Partial<PeriodGridLabels>;
};

type PeriodGridTableModel = {
  /** Oldest first. */
  columns: readonly PeriodGridColumn[];
  /** Each group draws as its own section. */
  groups: readonly (readonly PeriodGridRow[])[];
  fold?: (columns: readonly PeriodGridColumn[]) => PeriodGridFold;
};

export type PeriodGridProps = PeriodGridBase &
  (
    | {
        variant?: "grid" | "list" | "phone";
        checks: readonly PeriodGridCheck[];
        /** Weeks in chronological order, oldest first. */
        weeks: readonly PeriodGridWeek[];
        /** Most recent columns for the grid, or weeks shown before the list disclosure. */
        limit?: number;
        agent?: string;
        renderWeekState?: (state: PeriodGridWeekState) => ReactNode;
        /** Overrides the generated week and check table. */
        table?: PeriodGridTableModel & { name: string };
      }
    | ({ variant: "table" } & PeriodGridTableModel)
  );

type PeriodGridWeeksProps = Exclude<PeriodGridProps, { variant: "table" }>;

function statusOf(week: PeriodGridWeek, id: string): PeriodGridCheckState {
  const state = Object.hasOwn(week.checks, id) ? week.checks[id] : undefined;
  return state ?? (week.state === "missing" ? "missing" : "unchecked");
}

function markId(week: PeriodGridWeek, check: PeriodGridCheck) {
  return `${String(week.id.length)}:${week.id}${check.id}`;
}

function tableData(
  checks: PeriodGridWeeksProps["checks"],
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

export function CheckIndicator({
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
  PeriodGridWeeksProps,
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
                style={{ "--period-column": column + 2 } as CSSProperties}
                aria-hidden="true"
              />
            )}
            <span
              className={styles.date}
              style={{ "--period-column": column + 2 } as CSSProperties}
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
                  dir="ltr"
                  style={
                    {
                      "--period-column": column + 2,
                      gridRow: row + 2,
                    } as CSSProperties
                  }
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
  Pick<PeriodGridWeeksProps, "agent" | "renderWeekState"> & { limit: number }) {
  const { list } = useFormats();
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
              aria-label={list(
                checks.map(
                  ({ id, label }) =>
                    `${label}: ${text.checks[statusOf(week, id)]}`,
                ),
                "comma",
              )}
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
        <Collapsible>
          <CollapsiblePanel
            render={<ul role="list" />}
            className={cx(styles.list, styles.earlier)}
          >
            {earlier.map(row)}
          </CollapsiblePanel>
          <CollapsibleTrigger
            render={
              <Button
                variant="ghost"
                size="touch"
                className={styles.earlierButton}
              />
            }
          >
            {({ open }) =>
              open ? text.hideEarlier : text.showEarlier(earlier.length)
            }
          </CollapsibleTrigger>
        </Collapsible>
      )}
    </div>
  );
}

export function PeriodGrid({
  name,
  renderCheck,
  labels,
  state,
  className,
  ...props
}: PeriodGridProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const defaults = periodGridLabels(t);
  const text: PeriodGridLabels = {
    ...defaults,
    passed: (passed, total, current) =>
      current
        ? t("ui.patterns.periodGrid.passedSoFar", {
            passed: number(passed, { useGrouping: false }),
            total: number(total, { useGrouping: false }),
          })
        : t("ui.patterns.periodGrid.passed", {
            passed: number(passed, { useGrouping: false }),
            total: number(total, { useGrouping: false }),
          }),
    showEarlier: (weeks) =>
      t("ui.patterns.periodGrid.showEarlier", {
        weeks,
        formatted: number(weeks, { useGrouping: false }),
      }),
    ...labels,
  };
  const figureClass = cx(styles.figure, className);
  const hasPeriods =
    props.variant === "table"
      ? props.columns.length > 0
      : props.weeks.length > 0;
  const figureState =
    state?.kind === "loading"
      ? { ...state, shape: state.shape ?? ("rows" as const) }
      : state?.kind === "empty" || (!hasPeriods && state?.kind !== "failed")
        ? {
            kind: "empty" as const,
            message:
              state?.kind === "empty"
                ? (state.message ?? text.empty)
                : text.empty,
            illustration: false,
          }
        : state;

  if (props.variant === "table") {
    const { variant, columns, groups, fold, ...figureProps } = props;
    return (
      <Figure
        {...figureProps}
        className={figureClass}
        name={name}
        state={figureState}
      >
        {hasPeriods && (
          <TableContent
            variant={variant}
            name={name}
            columns={columns}
            groups={groups}
            fold={fold}
            renderCheck={renderCheck}
            text={text}
          />
        )}
      </Figure>
    );
  }

  const {
    checks,
    weeks,
    variant = "grid",
    limit,
    agent,
    renderWeekState,
    table,
    ...figureProps
  } = props;
  if (!hasPeriods) {
    return (
      <Figure
        {...figureProps}
        className={figureClass}
        name={name}
        state={figureState}
      />
    );
  }
  const newest = [...weeks].reverse();
  return (
    <Figure
      {...figureProps}
      className={figureClass}
      name={name}
      state={figureState}
      table={
        table ? (
          <TableContent
            variant="table"
            {...table}
            renderCheck={renderCheck}
            text={text}
          />
        ) : (
          tableData(checks, newest, text)
        )
      }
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
