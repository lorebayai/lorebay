"use client";

import { useTranslations } from "#translator";
import type { CSSProperties, MouseEvent, ReactNode } from "react";
import type { Translate } from "../../../messages";
import { useFormats } from "../../format";
import { cx } from "../../styles/cx";
import {
  FigureMark,
  FigureMarks,
  type FigureMarksProps,
  type FigureTableData,
} from "../figure";
import styles from "./bar-list.module.css";

export interface BarListSegment {
  id: string;
  label: string;
  /** Finite, nonnegative amount. */
  value: number;
}

export interface BarListRow {
  id: string;
  label: string;
  sublabel?: string;
  /** Inline supporting content, with its text equivalent for the mark and table. */
  detail?: { content: ReactNode; text: string };
  /** Finite, nonnegative amount. Defaults to the sum of the segments. */
  value?: number;
  segments?: readonly BarListSegment[];
  /** `null` shows an en dash with no bar when no earlier period exists. */
  previousValue?: number | null;
  href?: string;
  onNavigate?: (event: MouseEvent<HTMLAnchorElement>) => void;
}

export type BarListUnit =
  "count" | "money" | "gb" | ((value: number) => string);

type BarListLegend = readonly [current: string, previous: string];

export type BarListProps = Omit<
  FigureMarksProps,
  "children" | "dimNeighbors" | "initialMark"
> & {
  rows: readonly BarListRow[];
  /** Tint shows totals alone and suits short labels. */
  variant?: "track" | "tint";
  unit?: BarListUnit;
  /** Positive scale limit. Defaults to the largest displayed value with a floor of 1. */
  max?: number;
  legend?: BarListLegend;
  rowsClassName?: string;
};

function tableFormatter(t: Translate, unit: BarListUnit) {
  if (unit === "money")
    return (value: number) => t("ui.patterns.barList.money", { value });
  if (unit === "gb")
    return (value: number) => t("ui.patterns.barList.gb", { value });
  if (unit === "count")
    return (value: number) => t("ui.patterns.barList.count", { value });
  return unit;
}

function total(row: BarListRow) {
  return (
    row.value ?? row.segments?.reduce((sum, part) => sum + part.value, 0) ?? 0
  );
}

function rowLabel(row: BarListRow) {
  return [row.label, row.sublabel, row.detail?.text].filter(Boolean).join(" ");
}

export function barListTable(
  t: Translate,
  rows: readonly BarListRow[],
  {
    caption,
    unit = "count",
    legend = [t("ui.patterns.barList.now"), t("ui.patterns.barList.before")],
    rowColumn = t("ui.patterns.barList.nameColumn"),
    valueColumn = t("ui.patterns.barList.valueColumn"),
  }: {
    caption: string;
    unit?: BarListUnit;
    legend?: BarListLegend;
    rowColumn?: string;
    valueColumn?: string;
  },
): FigureTableData {
  const format = tableFormatter(t, unit);
  const paired = rows.some(({ previousValue }) => previousValue !== undefined);
  const parts = new Map<string, string>();
  for (const row of rows) {
    for (const part of row.segments ?? []) {
      if (!parts.has(part.id)) parts.set(part.id, part.label);
    }
  }
  return {
    caption,
    columns: [
      { id: "name", label: rowColumn },
      { id: "value", label: valueColumn, numeric: true },
      ...(paired ? [{ id: "previous", label: legend[1], numeric: true }] : []),
      ...Array.from(parts, ([id, label]) => ({
        id: `segment:${id}`,
        label,
        numeric: true,
      })),
    ],
    rows: rows.map((row) => {
      const segments = new Map(
        row.segments?.map(({ id, value }) => [id, value]),
      );
      return {
        id: row.id,
        cells: {
          name: rowLabel(row),
          value: format(total(row)),
          previous:
            row.previousValue === undefined
              ? ""
              : row.previousValue === null
                ? "–"
                : format(row.previousValue),
          ...Object.fromEntries(
            Array.from(parts.keys(), (id) => [
              `segment:${id}`,
              format(segments.get(id) ?? 0),
            ]),
          ),
        },
      };
    }),
  };
}

function barWidth(value: number, scale: number) {
  return value > 0
    ? `max(var(--space-3xs), ${String(Math.min(100, (value / scale) * 100))}%)`
    : "0%";
}

function RowName({ row }: { row: BarListRow }) {
  return (
    <p className={styles.name} data-slot="bar-list-name">
      {row.href ? (
        <a className={styles.link} href={row.href} onClick={row.onNavigate}>
          {row.label}
        </a>
      ) : (
        row.label
      )}
      {row.sublabel && <span className={styles.sublabel}> {row.sublabel}</span>}
      {row.detail && (
        <span data-slot="bar-list-detail"> {row.detail.content}</span>
      )}
    </p>
  );
}

function RowValue({
  value,
  formatted,
  previous,
}: {
  value: number;
  formatted: string;
  previous?: boolean;
}) {
  return (
    <span
      className={styles.amount}
      data-muted={previous || value === 0 || undefined}
    >
      {formatted}
    </span>
  );
}

function TrackLine({
  value,
  formatted,
  scale,
  previous,
}: {
  value: number;
  formatted: string;
  scale: number;
  previous?: boolean;
}) {
  return (
    <div className={styles.line}>
      <span className={styles.track} aria-hidden="true">
        <span
          className={styles.fill}
          data-previous={previous || undefined}
          data-zero={value === 0 || undefined}
          style={{ inlineSize: barWidth(value, scale) }}
        />
      </span>
      <RowValue value={value} formatted={formatted} previous={previous} />
    </div>
  );
}

function PreviousSlot({
  previous,
  scale,
  format,
}: {
  previous: number | null;
  scale: number;
  format: (value: number) => string;
}) {
  if (previous === null) {
    return (
      <div className={styles.line}>
        <span aria-hidden="true" />
        <span className={styles.amount} data-muted="true">
          –
        </span>
      </div>
    );
  }
  return (
    <TrackLine
      value={previous}
      formatted={format(previous)}
      scale={scale}
      previous
    />
  );
}

function SplitTrack({
  row,
  value,
  segments,
  scale,
  format,
  formatPercent,
}: {
  row: BarListRow;
  value: number;
  segments: readonly BarListSegment[];
  scale: number;
  format: (value: number) => string;
  formatPercent: (value: number) => string;
}) {
  return (
    <>
      <RowName row={row} />
      <div className={styles.line}>
        <div className={styles.track}>
          <div
            className={styles.segments}
            style={
              {
                inlineSize: barWidth(value, scale),
                "--segment-count": segments.length,
              } as CSSProperties
            }
          >
            {segments.map((part) => (
              <FigureMark
                key={part.id}
                value={`${String(row.id.length)}:${row.id}:${part.id}`}
                label={`${row.detail ? rowLabel(row) : row.label} · ${part.label}`}
                detail={`${format(part.value)} · ${formatPercent(part.value / value)}`}
                className={styles.segment}
                style={{ flexGrow: part.value }}
              >
                <span className={styles.segmentPaint} data-figure-anchor="" />
              </FigureMark>
            ))}
          </div>
        </div>
        <RowValue value={value} formatted={format(value)} />
      </div>
      <p className={styles.parts} aria-hidden="true">
        {segments.map((part) => (
          <span key={part.id}>
            <b>{format(part.value)}</b>&nbsp;{part.label}
          </span>
        ))}
      </p>
    </>
  );
}

export function BarList({
  rows,
  name,
  variant = "track",
  unit = "count",
  max,
  legend: givenLegend,
  className,
  rowsClassName,
  ...props
}: BarListProps) {
  const t = useTranslations();
  const { number, money } = useFormats();
  const legend: BarListLegend = givenLegend ?? [
    t("ui.patterns.barList.now"),
    t("ui.patterns.barList.before"),
  ];
  const format =
    unit === "money"
      ? (value: number) => money(value)
      : unit === "gb"
        ? (value: number) =>
            number(value, {
              style: "unit",
              unit: "gigabyte",
              unitDisplay: "short",
              maximumFractionDigits: 1,
            })
        : unit === "count"
          ? (value: number) => number(value, { maximumFractionDigits: 0 })
          : unit;
  const tint = variant === "tint";
  const items = rows.map((row) => {
    const value = total(row);
    return {
      row,
      value,
      formatted: format(value),
      previous: tint ? undefined : row.previousValue,
      parts:
        tint || value === 0
          ? []
          : (row.segments ?? []).filter((part) => part.value > 0),
    };
  });
  let inferredScale = 1;
  let valueWidth = 0;
  for (const { value, formatted, previous } of items) {
    inferredScale = Math.max(inferredScale, value, previous ?? 0);
    valueWidth = Math.max(
      valueWidth,
      Array.from(formatted).length,
      previous === undefined
        ? 0
        : previous === null
          ? 1
          : Array.from(format(previous)).length,
    );
  }
  const scale = max != null && max > 0 ? max : inferredScale;
  const paired = items.some(({ previous }) => previous !== undefined);

  return (
    <FigureMarks
      name={name}
      className={cx(styles.root, className)}
      data-variant={variant}
      {...props}
    >
      {paired && (
        <p className={styles.legend}>
          <span>
            <i aria-hidden="true" />
            {legend[0]}
          </span>
          <span>
            <i aria-hidden="true" />
            {legend[1]}
          </span>
        </p>
      )}
      <ul
        role="list"
        className={cx(styles.rows, rowsClassName)}
        style={{ "--value-width": `${String(valueWidth)}ch` } as CSSProperties}
      >
        {items.map(({ row, value, formatted, previous, parts }) => {
          const previousLabel =
            previous === undefined
              ? undefined
              : previous === null
                ? t("ui.patterns.barList.noPrevious", { label: legend[1] })
                : t("ui.patterns.barList.previous", {
                    label: legend[1],
                    value: format(previous),
                  });
          const label = rowLabel(row);
          const rowKey = `${String(row.id.length)}:${row.id}`;
          return (
            <li key={row.id}>
              {parts.length > 0 ? (
                <div className={styles.row} data-slot="bar-list-split-row">
                  <SplitTrack
                    row={row}
                    value={value}
                    segments={parts}
                    scale={scale}
                    format={format}
                    formatPercent={(ratio) =>
                      number(ratio, { style: "percent" })
                    }
                  />
                  {previous != null && (
                    <FigureMark
                      value={rowKey}
                      label={`${label} · ${legend[1]}`}
                      detail={format(previous)}
                      className={styles.previousMark}
                    >
                      <TrackLine
                        value={previous}
                        formatted={format(previous)}
                        scale={scale}
                        previous
                      />
                    </FigureMark>
                  )}
                </div>
              ) : row.href && !tint ? (
                <div
                  className={styles.row}
                  data-slot="bar-list-linked-row"
                  data-paired={previous !== undefined || undefined}
                >
                  <RowName row={row} />
                  <FigureMark
                    value={rowKey}
                    label={
                      previousLabel ? `${label} · ${previousLabel}` : label
                    }
                    detail={formatted}
                    className={styles.rowMark}
                    data-paired={previous !== undefined || undefined}
                  >
                    <TrackLine
                      value={value}
                      formatted={formatted}
                      scale={scale}
                    />
                    {previous !== undefined && (
                      <PreviousSlot
                        previous={previous}
                        scale={scale}
                        format={format}
                      />
                    )}
                  </FigureMark>
                </div>
              ) : (
                <FigureMark
                  value={rowKey}
                  label={previousLabel ? `${label} · ${previousLabel}` : label}
                  detail={formatted}
                  className={cx(styles.row, styles.rowMark)}
                  data-paired={previous !== undefined || undefined}
                >
                  {tint ? (
                    <>
                      <div className={styles.tintCell}>
                        {value > 0 && (
                          <span
                            aria-hidden="true"
                            className={styles.tint}
                            style={{ inlineSize: barWidth(value, scale) }}
                          />
                        )}
                        <RowName row={row} />
                      </div>
                      <RowValue value={value} formatted={formatted} />
                    </>
                  ) : (
                    <>
                      <RowName row={row} />
                      <TrackLine
                        value={value}
                        formatted={formatted}
                        scale={scale}
                      />
                      {previous !== undefined && (
                        <PreviousSlot
                          previous={previous}
                          scale={scale}
                          format={format}
                        />
                      )}
                    </>
                  )}
                </FigureMark>
              )}
            </li>
          );
        })}
      </ul>
    </FigureMarks>
  );
}
