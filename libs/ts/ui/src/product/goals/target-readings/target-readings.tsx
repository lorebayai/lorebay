"use client";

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

const numbers = new Intl.NumberFormat("en-US", {
  maximumSignificantDigits: 15,
});
const days = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
});

/** The reading's day, such as "Nov 15"; an unparseable time prints as given. */
export function readingDate(at: string) {
  const time = Date.parse(at);
  return Number.isNaN(time) ? at : days.format(time);
}

export function measure(value: number, unit: string) {
  return `${numbers.format(value)} ${unit}`;
}

/** The target in Core's words, such as "at most 120 ms". */
export function targetWords(
  direction: TargetDirection,
  target: number,
  unit: string,
) {
  return `${direction === "at_most" ? "at most" : "at least"} ${measure(target, unit)}`;
}

export function meetsTarget(
  value: number,
  direction: TargetDirection,
  target: number,
) {
  return direction === "at_most" ? value <= target : value >= target;
}

/** A reading in Core's words, such as "117 ms · Dana checked this" or "Quill reports 115 ms". */
export function readingWords({
  value,
  unit,
  source,
  independent,
}: Pick<TargetReading, "value" | "unit" | "source" | "independent">) {
  const amount = measure(value, unit);
  return independent
    ? `${amount} · ${source} checked this`
    : `${source} reports ${amount}`;
}

export function datedReadingWords(reading: TargetReading) {
  return `${readingWords(reading)} · ${readingDate(reading.at)}`;
}

/** The line that ends a figure with readings left out, such as "and 12 earlier readings". */
export function leftOutWords(count: number) {
  return `and ${numbers.format(count)} earlier ${count === 1 ? "reading" : "readings"}`;
}

/** The reading that sets a check's state, such as "118 ms · at most 120 ms · Dana checked this · Nov 15". */
export function readingStateWords(
  reading: TargetReading,
  {
    direction,
    target,
    unit,
  }: Pick<TargetReadingsProps, "direction" | "target" | "unit">,
) {
  const amount = measure(reading.value, reading.unit);
  const goal = targetWords(direction, target, unit);
  return reading.independent
    ? `${amount} · ${goal} · ${reading.source} checked this · ${readingDate(reading.at)}`
    : `${reading.source} reports ${amount} · ${goal}`;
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
  name = "Readings",
  className,
}: TargetReadingsProps) {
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
    label: readingDate(reading.at),
    value: reading.value,
    formattedValue: readingWords(reading),
    name: datedReadingWords(reading),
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
        name={name}
        points={points}
        scale="time"
        references={[
          {
            id: "target",
            value: target,
            label: targetWords(direction, target, unit),
          },
          {
            id: "baseline",
            value: baseline,
            label: `baseline ${measure(baseline, unit)}`,
            tone: "faint",
          },
        ]}
        min={min}
        max={max}
        wash={false}
        empty="references"
        endPosition={side}
        nowLabel=""
        formatValue={(value) => measure(value, unit)}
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
                Version {String(group.version)}
              </p>
              <ul className={styles.list}>
                {group.readings.map((reading, index) => (
                  <li key={`${reading.at}-${String(index)}`}>
                    {datedReadingWords(reading)}
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}
      {readingsLeftOut > 0 && (
        <p className={styles.leftOut} aria-hidden="true">
          {leftOutWords(readingsLeftOut)}
        </p>
      )}
    </div>
  );
}
