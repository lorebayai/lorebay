"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { useFormats, type Formats } from "../../../format";
import { LineChart, type LineChartPoint } from "../../../patterns/line-chart";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import styles from "./target-readings.module.css";

export type TargetDirection = "at_most" | "at_least";

export interface TargetReading {
  /** ISO 8601 time the reading was recorded. */
  at: string;
  /** The measured value, in `unit`. */
  value: number;
  /** The unit the reading was recorded in; an earlier version may have used another. */
  unit: string;
  /** The source's name as Core gives it, such as "Dana" or "Scout (Gemini CLI)". */
  source: string;
  independent: boolean;
  /** Whether evidence is attached; omitted treats independent readings as evidenced. */
  evidenced?: boolean;
  /** True on the one reading that sets the check's state. */
  setsState: boolean;
  /** The check's wording version the reading was recorded on. */
  version: number;
}

export interface TargetReadingsProps {
  readings: readonly TargetReading[];
  /** The check's current wording version; readings on it draw on the line. */
  version: number;
  target: number;
  baseline: number;
  unit: string;
  direction: TargetDirection;
  /** The figure's text twin, one line each, as the page gives it. */
  lines: readonly string[];
  /** Readings left out: those older than the latest 100, apart from the one that sets the state. */
  readingsLeftOut?: number;
  name?: string;
  className?: string;
}

/** The reading's day, such as "Nov 15"; an unparseable time prints as given. */
export function readingDate(formats: Formats, at: string) {
  return Number.isNaN(Date.parse(at)) ? at : formats.monthDay(at);
}

export function measure(
  t: Translate,
  formats: Formats,
  value: number,
  unit: string,
) {
  return t("ui.goalChecks.targetReadings.measure", {
    value: formats.number(value, { maximumSignificantDigits: 15 }),
    unit,
  });
}

/** The target in Core's words, such as "at most 120 ms". */
export function targetWords(
  t: Translate,
  formats: Formats,
  direction: TargetDirection,
  target: number,
  unit: string,
) {
  return t("ui.goalChecks.targetReadings.target", {
    direction,
    value: measure(t, formats, target, unit),
  });
}

export function meetsTarget(
  value: number,
  direction: TargetDirection,
  target: number,
) {
  return direction === "at_most" ? value <= target : value >= target;
}

function isChecked(reading: Pick<TargetReading, "independent" | "evidenced">) {
  return reading.independent && reading.evidenced !== false;
}

/** A reading in Core's words, such as "117 ms · Dana checked this" or "Quill reports 115 ms". */
export function readingWords(
  t: Translate,
  formats: Formats,
  {
    value,
    unit,
    source,
    independent,
    evidenced,
  }: Pick<
    TargetReading,
    "value" | "unit" | "source" | "independent" | "evidenced"
  >,
) {
  const amount = measure(t, formats, value, unit);
  return isChecked({ independent, evidenced })
    ? t("ui.goalChecks.targetReadings.checked", { amount, source })
    : t("ui.goalChecks.targetReadings.reports", { amount, source });
}

export function datedReadingWords(
  t: Translate,
  formats: Formats,
  reading: TargetReading,
) {
  const amount = measure(t, formats, reading.value, reading.unit);
  const date = readingDate(formats, reading.at);
  return isChecked(reading)
    ? t("ui.goalChecks.targetReadings.checkedDated", {
        amount,
        source: reading.source,
        date,
      })
    : t("ui.goalChecks.targetReadings.reportsDated", {
        amount,
        source: reading.source,
        date,
      });
}

/** The line that ends a figure with readings left out, such as "and 12 earlier readings". */
export function leftOutWords(t: Translate, count: number) {
  return t("ui.goalChecks.targetReadings.leftOut", { count });
}

/** The reading that sets a check's state, such as "118 ms · at most 120 ms · Dana checked this · Nov 15". */
export function readingStateWords(
  t: Translate,
  formats: Formats,
  reading: TargetReading,
  {
    direction,
    target,
    unit,
  }: Pick<TargetReadingsProps, "direction" | "target" | "unit">,
) {
  const amount = measure(t, formats, reading.value, reading.unit);
  const goal = targetWords(t, formats, direction, target, unit);
  return isChecked(reading)
    ? t("ui.goalChecks.targetReadings.stateChecked", {
        amount,
        target: goal,
        source: reading.source,
        date: readingDate(formats, reading.at),
      })
    : t("ui.goalChecks.targetReadings.stateReports", {
        amount,
        target: goal,
        source: reading.source,
      });
}

function byTime(first: TargetReading, second: TargetReading) {
  return Date.parse(first.at) - Date.parse(second.at);
}

// The readings under the end label crowd one side of it; the label takes the other.
// The label spans about 15% of a phone-width figure, so look back over that share of its time.
function endSide(readings: readonly TargetReading[]): "above" | "below" {
  const latest = readings.at(-1);
  const first = readings[0];
  if (!latest || !first) return "above";
  const end = Date.parse(latest.at);
  const reach = end - (end - Date.parse(first.at)) * 0.15;
  const before = readings.slice(0, -1);
  const lastFour = before.length - 4;
  const near = before.filter(
    ({ at }, index) => index >= lastFour || Date.parse(at) >= reach,
  );
  const higher = near.filter(({ value }) => value > latest.value).length;
  const lower = near.filter(({ value }) => value < latest.value).length;
  return higher > lower ? "below" : "above";
}

function domain(values: readonly number[], side: "above" | "below") {
  const low = Math.min(...values);
  const high = Math.max(...values);
  const range = high - low;
  const pad = range * 0.18 || Math.abs(high) * 0.1 || 1;
  const floor = low - (side === "below" ? pad + range * 0.3 : pad);
  return {
    min: low >= 0 ? Math.max(0, floor) : floor,
    max: high + pad,
  };
}

export function TargetReadings({
  readings,
  version,
  target,
  baseline,
  unit,
  direction,
  lines,
  readingsLeftOut = 0,
  name,
  className,
}: TargetReadingsProps) {
  const t = useTranslations();
  const formats = useFormats();
  const current = readings
    .filter((reading) => reading.version === version)
    .sort(byTime);
  const earlier = [
    ...new Set(
      readings
        .filter((reading) => reading.version < version)
        .map((reading) => reading.version),
    ),
  ]
    .sort((first, second) => second - first)
    .map((earlierVersion) => ({
      version: earlierVersion,
      readings: readings
        .filter((reading) => reading.version === earlierVersion)
        .sort((first, second) => byTime(second, first)),
    }));
  const points: LineChartPoint[] = current.map((reading, index) => ({
    id: `${reading.at}-${String(index)}`,
    label: readingDate(formats, reading.at),
    value: reading.value,
    formattedValue: readingWords(t, formats, reading),
    name: datedReadingWords(t, formats, reading),
    mark: reading.independent ? "solid" : "hollow",
    at: reading.at,
    emphasis: reading.setsState,
  }));
  const side = endSide(current);
  const { min, max } = domain(
    [target, baseline, ...current.map(({ value }) => value)],
    side,
  );

  return (
    <div className={cx(styles.root, className)}>
      <LineChart
        name={name ?? t("ui.goalChecks.targetReadings.name")}
        points={points}
        scale="time"
        references={[
          {
            id: "target",
            value: target,
            label: targetWords(t, formats, direction, target, unit),
          },
          {
            id: "baseline",
            value: baseline,
            label: t("ui.goalChecks.targetReadings.baseline", {
              value: measure(t, formats, baseline, unit),
            }),
            tone: "faint",
          },
        ]}
        min={min}
        max={max}
        wash={false}
        empty="references"
        endPosition={side}
        nowLabel=""
        formatValue={(value) => measure(t, formats, value, unit)}
      />
      <VisuallyHidden render={<ul />}>
        {lines.map((line, index) => (
          <li key={`${String(index)}-${line}`}>{line}</li>
        ))}
      </VisuallyHidden>
      {earlier.length > 0 && (
        <div className={styles.earlier} aria-hidden="true">
          {earlier.map((group) => (
            <section key={group.version} className={styles.version}>
              <p className={styles.versionName}>
                {t("ui.goalChecks.targetReadings.version", {
                  version: String(group.version),
                })}
              </p>
              <ul className={styles.list}>
                {group.readings.map((reading, index) => (
                  <li key={`${reading.at}-${String(index)}`}>
                    {datedReadingWords(t, formats, reading)}
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}
      {readingsLeftOut > 0 && (
        <p className={styles.leftOut} aria-hidden="true">
          {leftOutWords(t, readingsLeftOut)}
        </p>
      )}
    </div>
  );
}
