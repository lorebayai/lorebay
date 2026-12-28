"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useLayoutEffect, useRef, type CSSProperties } from "react";
import { useTranslations } from "#translator";
import type { Translate } from "../../../messages";
import { useFormats } from "../../format";
import { cx } from "../../styles/cx";
import { FigureMark, FigureMarks, type FigureTableData } from "../figure";
import styles from "./bar-series.module.css";

export interface BarSeriesPoint {
  id: string;
  label: string;
  /** Finite amount for a single period; negative corrections show as text with no bar. */
  value: number;
  tick?: string;
  incomplete?: boolean;
  /** A reported interval covers this period without allocating its total to the period. */
  unallocated?: boolean;
}

export type BarSeriesUnit =
  "money" | "count" | "gb" | ((value: number) => string);

export type BarSeriesProps = Omit<
  PartProps<"div">,
  "children" | "className"
> & {
  className?: string;
  name: string;
  /** Oldest period first. */
  points: readonly BarSeriesPoint[];
  size?: "widget" | "word";
  variant?: "one" | "latest";
  unit?: BarSeriesUnit;
  /** Supply a reference value or use true to show the series mean. */
  average?: number | true;
  values?: "last" | "peak" | "all" | "none";
  ticks?: "auto" | "all" | "ends" | "none";
  /** Pass an empty string when the last bucket does not name the current period. */
  latestLabel?: string;
  max?: number;
  /** Widget plot height in pixels, excluding labels and axis. */
  height?: number;
};

type BarSeriesTableOptions = Pick<BarSeriesProps, "unit" | "latestLabel"> & {
  caption: string;
  periodColumn?: string;
  valueColumn?: string;
};

function formatTableValue(t: Translate, unit: BarSeriesUnit, value: number) {
  if (typeof unit === "function") return unit(value);
  if (unit === "money") return t("ui.charts.barSeries.money", { value });
  if (unit === "gb") return t("ui.charts.barSeries.gb", { value });
  return t("ui.charts.barSeries.amount", { value });
}

function periodLabel(t: Translate, point: BarSeriesPoint, latest: string) {
  const values = { period: point.label, latest };
  if (latest) {
    if (point.unallocated)
      return t("ui.charts.barSeries.latestIncomplete", values);
    return point.incomplete
      ? t("ui.charts.barSeries.latestSoFar", values)
      : t("ui.charts.barSeries.latest", values);
  }
  return point.incomplete || point.unallocated
    ? t("ui.charts.barSeries.incomplete", values)
    : point.label;
}

export function barSeriesTable(
  t: Translate,
  points: readonly BarSeriesPoint[],
  {
    caption,
    unit = "money",
    latestLabel = t("ui.charts.barSeries.today"),
    periodColumn = t("ui.charts.barSeries.dayColumn"),
    valueColumn = t("ui.charts.barSeries.valueColumn"),
  }: BarSeriesTableOptions,
): FigureTableData {
  return {
    caption,
    columns: [
      { id: "period", label: periodColumn },
      { id: "value", label: valueColumn, numeric: true },
    ],
    rows: points.map((point, index) => ({
      id: point.id,
      cells: {
        period: periodLabel(
          t,
          point,
          index === points.length - 1 ? latestLabel : "",
        ),
        value: formatTableValue(t, unit, point.value),
      },
    })),
  };
}

const draftHeights = [40, 68, 30, 54, 82, 46, 60];

function percentage(value: number, max: number) {
  return `${Math.min(100, (value / max) * 100).toFixed(2)}%`;
}

function fixedLayout(
  axis: HTMLDivElement,
  ticks: NonNullable<BarSeriesProps["ticks"]>,
) {
  const root = axis.parentElement;
  if (!root || !axis.clientWidth) return;
  const labels = Array.from(
    axis.querySelectorAll<HTMLElement>(":scope > span"),
  );
  const slot = axis.clientWidth / labels.length;
  const widest = Math.max(
    ...labels.map(
      (label) => label.firstElementChild?.getBoundingClientRect().width ?? 0,
    ),
  );
  const last = labels.length - 1;
  const step =
    ticks === "all"
      ? 1
      : ticks === "ends"
        ? labels.length
        : Math.max(1, Math.ceil((widest + 8) / slot));
  const edge = step > 1 ? (1.5 * widest + 8) / slot - 0.5 : 0;
  labels.forEach((label, index) => {
    const show =
      index === 0 ||
      index === last ||
      ((last - index) % step === 0 && index >= edge && last - index >= edge);
    label.toggleAttribute("data-omitted", !show);
    label.toggleAttribute(
      "data-start",
      index === 0 && (step > 1 || ticks === "ends"),
    );
    label.toggleAttribute(
      "data-end",
      index === last && index > 0 && (step > 1 || ticks === "ends"),
    );
  });

  const columns = Array.from(
    root.querySelectorAll<HTMLElement>(`.${String(styles.column)}`),
  );
  const bounds = columns.map((column) => column.getBoundingClientRect());
  const plotHeight =
    root.querySelector<HTMLElement>(`.${String(styles.columns)}`)
      ?.clientHeight ?? 0;
  root.style.setProperty("--bar-plot-width", `${String(axis.clientWidth)}px`);
  let labelRoom = 0;
  const placed: { left: number; right: number; bottom: number; top: number }[] =
    [];
  for (let index = columns.length - 1; index >= 0; index -= 1) {
    const label = columns[index]?.querySelector<HTMLElement>(
      `.${String(styles.value)}`,
    );
    const boundsAtIndex = bounds[index];
    if (!label || !boundsAtIndex) continue;
    const height = label.offsetHeight;
    const over = label.offsetWidth > boundsAtIndex.width;
    label.toggleAttribute("data-start", over && index === 0);
    label.toggleAttribute("data-end", over && index > 0 && index === last);
    const { left, right } = label.getBoundingClientRect();
    const ownHeight =
      Number.parseFloat(
        columns[index]?.style.getPropertyValue("--bar-height") ?? "0",
      ) || 0;
    let basePct = ownHeight;
    if (over) {
      // Keep a value wider than its slot clear of the bars it straddles.
      basePct = Math.max(
        ownHeight,
        ...columns.map((neighbor, neighborIndex) => {
          const box = bounds[neighborIndex];
          return box && box.right > left && box.left < right
            ? Number.parseFloat(
                neighbor.style.getPropertyValue("--bar-height"),
              ) || 0
            : 0;
        }),
      );
      label.style.setProperty("--bar-value-lift", `${String(basePct)}%`);
    } else {
      label.style.removeProperty("--bar-value-lift");
    }
    const base = (basePct / 100) * plotHeight;
    let extra = 0;
    const hits = () =>
      placed.find(
        (p) =>
          left < p.right + 4 &&
          right + 4 > p.left &&
          base + extra < p.top + 2 &&
          base + extra + height + 2 > p.bottom,
      );
    let collision = hits();
    while (collision) {
      extra = collision.top + 4 - base;
      collision = hits();
    }
    if (extra > 0) {
      label.style.setProperty("--bar-value-offset", `${String(extra)}px`);
    } else {
      label.style.removeProperty("--bar-value-offset");
    }
    placed.push({
      left,
      right,
      bottom: base + extra,
      top: base + extra + height,
    });
    labelRoom = Math.max(labelRoom, base + extra + height + 8 - plotHeight);
  }
  root.style.setProperty("--bar-label-room", `${String(labelRoom)}px`);
}

export function BarSeries({
  name,
  points,
  size = "widget",
  variant = "one",
  unit = "money",
  average,
  values = "last",
  ticks = "auto",
  latestLabel: givenLatestLabel,
  max,
  height,
  className,
  render,
  ...props
}: BarSeriesProps) {
  const t = useTranslations();
  const { locale, money, number } = useFormats();
  const latestLabel = givenLatestLabel ?? t("ui.charts.barSeries.today");
  const formatValue = (value: number) => {
    if (typeof unit === "function") return unit(value);
    if (unit === "money") return money(value);
    if (unit === "gb")
      return number(value, {
        style: "unit",
        unit: "gigabyte",
        unitDisplay: "short",
        maximumFractionDigits: 1,
      });
    return number(value, { maximumFractionDigits: 1 });
  };
  const axisRef = useRef<HTMLDivElement>(null);
  const word = size === "word";
  const hasPositiveValue = points.some(({ value }) => value > 0);
  const hasNegativeValue = points.some(({ value }) => value < 0);
  const draft =
    !hasPositiveValue &&
    !hasNegativeValue &&
    !points.some(({ unallocated }) => unallocated);
  const last = points.length - 1;
  const peak = points.reduce(
    (high, point, index) =>
      point.value > (points[high]?.value ?? 0) ? index : high,
    0,
  );

  useLayoutEffect(() => {
    const axis = axisRef.current;
    if (!axis) return;
    const fit = () => {
      fixedLayout(axis, ticks);
    };
    fit();
    const resize = new ResizeObserver(fit);
    resize.observe(axis);
    for (const label of axis.querySelectorAll(":scope > span > span")) {
      resize.observe(label);
    }
    return () => {
      resize.disconnect();
    };
  }, [draft, word, ticks, points, unit, values, latestLabel]);

  const reference =
    word || draft
      ? undefined
      : average === true
        ? points.reduce((sum, { value }) => sum + value, 0) / points.length
        : average;
  const top =
    max && max > 0
      ? max
      : Math.max(points[peak]?.value ?? 0, reference ?? 0) || 1;
  const averagePosition =
    reference === undefined ? undefined : percentage(reference, top);
  const averageText =
    reference === undefined
      ? undefined
      : t("ui.charts.barSeries.average", {
          value: formatValue(
            Math.abs(reference) >= 0.01
              ? Math.round(reference * 100) / 100
              : reference,
          ),
        });

  const chart = draft ? (
    <div className={styles.columns} dir="ltr">
      {Array.from(
        { length: word ? 14 : Math.max(points.length, 7) },
        (_, index) => (
          <div
            className={styles.column}
            key={index}
            style={
              {
                "--bar-height": `${String(draftHeights[index % draftHeights.length])}%`,
              } as CSSProperties
            }
          >
            <span className={styles.bar} />
          </div>
        ),
      )}
    </div>
  ) : (
    <>
      <FigureMarks
        className={styles.columns}
        dir="ltr"
        name={name}
        initialMark={points[last]?.id}
        aria-description={averageText}
      >
        {points.map((point, index) => {
          const isLast = index === last;
          const isNegative = point.value < 0;
          const isZero = point.value <= 0;
          const value = formatValue(point.value);
          const printed =
            !word &&
            (hasPositiveValue || hasNegativeValue) &&
            (isNegative ||
              values === "all" ||
              (values === "peak" && index === peak) ||
              (isLast && (values === "last" || values === "peak")));
          return (
            <FigureMark
              className={styles.column}
              key={point.id}
              value={point.id}
              label={periodLabel(t, point, isLast ? latestLabel : "")}
              detail={value}
              style={
                {
                  "--bar-height": percentage(Math.max(0, point.value), top),
                } as CSSProperties
              }
              data-negative={isNegative || undefined}
              data-zero={isZero || undefined}
              data-unallocated={point.unallocated || undefined}
              data-soft={(variant === "latest" && !isLast) || undefined}
              data-incomplete={
                point.incomplete || point.unallocated || undefined
              }
            >
              <span
                className={styles.bar}
                data-figure-anchor=""
                data-negative={isNegative || undefined}
                data-zero={isZero || undefined}
                aria-hidden="true"
              />
              {printed && (
                <span className={styles.value} aria-hidden="true">
                  {value}
                </span>
              )}
            </FigureMark>
          );
        })}
        {averageText !== undefined && (
          <span className={styles.averageLine} aria-hidden="true" />
        )}
      </FigureMarks>
      {averageText !== undefined && (
        <div className={styles.gutter} aria-hidden="true">
          <span>{averageText}</span>
        </div>
      )}
      {!word && ticks !== "none" && (
        <div ref={axisRef} className={styles.axis} dir="ltr" aria-hidden="true">
          {points.map((point, index) => (
            <span key={point.id}>
              <span dir="auto">
                {index === last && latestLabel
                  ? locale.startsWith("en")
                    ? latestLabel.charAt(0).toUpperCase() + latestLabel.slice(1)
                    : latestLabel
                  : (point.tick ?? point.label)}
              </span>
            </span>
          ))}
        </div>
      )}
    </>
  );

  return renderElement(
    "div",
    mergeProps(
      {
        className: cx(styles.series, className),
        role: draft ? "img" : undefined,
        "aria-label": draft
          ? t("ui.charts.barSeries.empty", { name })
          : undefined,
        "data-size": size,
        "data-variant": variant,
        "data-draft": draft || undefined,
        "data-average": averagePosition !== undefined || undefined,
        style: {
          "--bar-plot-height":
            height === undefined ? undefined : `${String(height)}px`,
          "--bar-average": averagePosition,
        } as CSSProperties,
        children: chart,
      },
      props,
    ),
    render,
  );
}
