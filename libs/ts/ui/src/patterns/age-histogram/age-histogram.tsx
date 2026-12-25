import { BarSeries, barSeriesTable } from "@lorebay/ui/bar-series";
import type { FigureTableData } from "@lorebay/ui/figure";
import { StackedBar } from "@lorebay/ui/stacked-bar";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useTranslations } from "#translator";
import type { Translate } from "../../../messages";
import { useFormats } from "../../format";
import { cx } from "../../styles/cx";
import styles from "./age-histogram.module.css";

const bucketIds = [
  "today",
  "oneToThreeDays",
  "fourToSevenDays",
  "older",
] as const;

export type AgeBucket = (typeof bucketIds)[number];

export type AgeHistogramCounts = Record<AgeBucket, number>;

export interface AgeHistogramLabels {
  /** Each bucket's short tick and its full age range. */
  buckets: Record<AgeBucket, { tick: string; label: string }>;
  oldest: (age: string) => string;
  caption: string;
  periodColumn: string;
  valueColumn: string;
}

export function ageHistogramLabels(t: Translate): AgeHistogramLabels {
  return {
    buckets: {
      today: {
        tick: t("ui.patterns.ageHistogram.todayTick"),
        label: t("ui.patterns.ageHistogram.todayRange"),
      },
      oneToThreeDays: {
        tick: t("ui.patterns.ageHistogram.oneToThreeDaysTick"),
        label: t("ui.patterns.ageHistogram.oneToThreeDaysRange"),
      },
      fourToSevenDays: {
        tick: t("ui.patterns.ageHistogram.fourToSevenDaysTick"),
        label: t("ui.patterns.ageHistogram.fourToSevenDaysRange"),
      },
      older: {
        tick: t("ui.patterns.ageHistogram.olderTick"),
        label: t("ui.patterns.ageHistogram.olderRange"),
      },
    },
    oldest: (age) => t("ui.patterns.ageHistogram.oldest", { age }),
    caption: t("ui.patterns.ageHistogram.caption"),
    periodColumn: t("ui.patterns.ageHistogram.periodColumn"),
    valueColumn: t("ui.patterns.ageHistogram.valueColumn"),
  };
}

export type AgeHistogramProps = Omit<
  PartProps<"div">,
  "children" | "className"
> & {
  className?: string;
  name: string;
  /** One nonnegative whole count per age bucket. */
  counts: Readonly<AgeHistogramCounts>;
  variant?: "bars" | "compact" | "words";
  /** Plot height in pixels for the bars variant. */
  height?: number;
  /** Display age for the compact and words variants. */
  oldest?: string;
  labels?: Partial<AgeHistogramLabels>;
};

const minutesPerDay = 24 * 60;

/** Place each elapsed wait in its bucket. Today covers waits under 24 hours. */
export function countWaitAges(minutes: readonly number[]): AgeHistogramCounts {
  const counts: AgeHistogramCounts = {
    today: 0,
    oneToThreeDays: 0,
    fourToSevenDays: 0,
    older: 0,
  };
  for (const wait of minutes) {
    if (!Number.isFinite(wait) || wait < 0) continue;
    if (wait < minutesPerDay) counts.today++;
    else if (wait < 4 * minutesPerDay) counts.oneToThreeDays++;
    else if (wait < 8 * minutesPerDay) counts.fourToSevenDays++;
    else counts.older++;
  }
  return counts;
}

function bucketPoints(
  counts: Readonly<AgeHistogramCounts>,
  buckets: AgeHistogramLabels["buckets"],
) {
  return bucketIds.map((id) => ({ id, ...buckets[id], value: counts[id] }));
}

function nonEmptyBucketPoints(
  counts: Readonly<AgeHistogramCounts>,
  buckets: AgeHistogramLabels["buckets"],
) {
  return bucketPoints(counts, buckets).filter(({ value }) => value > 0);
}

/** The oldest wait and non-empty bucket words in display order. */
export function ageHistogramParts(
  t: Translate,
  counts: AgeHistogramCounts,
  oldest?: string,
  labels?: Partial<AgeHistogramLabels>,
): string[] {
  const text = { ...ageHistogramLabels(t), ...labels };
  const words = oldest ? [text.oldest(oldest)] : [];
  for (const { tick, value } of nonEmptyBucketPoints(counts, text.buckets)) {
    words.push(t("ui.patterns.ageHistogram.bucketCount", { tick, value }));
  }
  return words;
}

/** Summarize the oldest wait and the buckets with items in display order. */
export function ageHistogramWords(
  t: Translate,
  counts: AgeHistogramCounts,
  oldest?: string,
  labels?: Partial<AgeHistogramLabels>,
): string {
  return ageHistogramParts(t, counts, oldest, labels).join(" · ");
}

export function ageHistogramTable(
  t: Translate,
  counts: Readonly<AgeHistogramCounts>,
  valueColumn?: string,
  labels?: Partial<AgeHistogramLabels>,
): FigureTableData {
  const text = { ...ageHistogramLabels(t), ...labels };
  return barSeriesTable(t, bucketPoints(counts, text.buckets), {
    caption: text.caption,
    periodColumn: text.periodColumn,
    valueColumn: valueColumn ?? text.valueColumn,
    latestLabel: "",
    unit: "count",
  });
}

export function AgeHistogram({
  counts,
  name,
  variant = "bars",
  height,
  oldest,
  labels,
  className,
  render,
  ...props
}: AgeHistogramProps) {
  const t = useTranslations();
  const { list, number } = useFormats();
  const text = { ...ageHistogramLabels(t), ...labels };
  const points = nonEmptyBucketPoints(counts, text.buckets);
  const wordsOnly = variant === "words";
  const oldestText = oldest ? text.oldest(oldest) : undefined;
  const summary = wordsOnly
    ? list(
        [name, ageHistogramWords(t, counts, oldest, labels)].filter(Boolean),
        "comma",
      )
    : undefined;

  return renderElement(
    "div",
    mergeProps(
      {
        className: cx(styles.root, className),
        "data-variant": variant,
        role: wordsOnly ? "img" : undefined,
        "aria-label": summary,
        children:
          variant === "bars" ? (
            <BarSeries
              name={name}
              points={points}
              unit="count"
              values="all"
              ticks="all"
              latestLabel=""
              height={height}
            />
          ) : (
            <>
              {variant === "compact" && (
                <StackedBar
                  name={name}
                  parts={points.map(({ id, tick, value }) => ({
                    id,
                    label: tick,
                    count: value,
                  }))}
                  legend={false}
                />
              )}
              <p className={styles.words} aria-hidden={wordsOnly || undefined}>
                {oldestText && <span>{oldestText}</span>}
                {points.map(({ id, tick, value }) => (
                  <span key={id}>
                    {tick}
                    {"\u00a0"}
                    <b>{number(value)}</b>
                  </span>
                ))}
              </p>
            </>
          ),
      },
      props,
    ),
    render,
  );
}
