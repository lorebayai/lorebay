"use client";

import { useTranslations } from "#translator";
import { Meter as UiMeter } from "@ui-sdk/react/meter";
import { useId, type CSSProperties, type ReactNode } from "react";
import { useFormats } from "../../format";
import { cx } from "../../styles/cx";
import { MeterMarks, type MeterMark } from "./meter-marks";
import {
  MeterTickLabels,
  type MeterTick,
  type PositionedTick,
} from "./meter-ticks";
import styles from "./meter-gauge.module.css";

export type { MeterTick } from "./meter-ticks";

export interface MeterSegment {
  value: number;
  label: string;
  detail?: string;
}

export interface MeterGaugeProps {
  name: string;
  value: number;
  min?: number;
  max: number;
  formatValue?: (value: number) => string;
  formatLabel?: (value: number) => string;
  label?: ReactNode;
  context?: ReactNode;
  /** Accessible reading for a custom label or context that contains markup. */
  valueText?: string;
  form?: "above" | "right";
  labelWidth?: number;
  ticks?: readonly MeterTick[];
  end?: string;
  /** Amounts that make up the used part of the range, in track order. */
  segments?: readonly MeterSegment[];
  segmentLabels?: boolean;
  /** Set for names people wrote, such as goals, so the key never lowercases them. */
  keepLabelCase?: boolean;
  usedLabel?: string;
  restLabel?: string;
  overLabel?: string;
  draft?: boolean;
  stale?: boolean;
  className?: string;
}

export function MeterGauge({
  name,
  value,
  min = 0,
  max,
  formatValue,
  formatLabel,
  label,
  context,
  valueText,
  form = "above",
  labelWidth,
  ticks = [],
  end,
  segments,
  segmentLabels = true,
  keepLabelCase = false,
  usedLabel,
  restLabel,
  overLabel,
  draft = false,
  stale = false,
  className,
}: MeterGaugeProps) {
  const t = useTranslations();
  const formats = useFormats();
  const formatAmount =
    formatValue ?? ((amount: number) => formats.number(amount));
  const formatReading = formatLabel ?? formatAmount;
  const usedText = usedLabel ?? t("ui.primitives.meterGauge.used");
  const restText =
    restLabel ??
    t("ui.primitives.meterGauge.rest", { max: formatReading(max) });
  const overText =
    overLabel ??
    t("ui.primitives.meterGauge.over", { max: formatReading(max) });
  const descriptionId = useId();
  const reading = draft || !Number.isFinite(value) ? min : value;
  const bounded = Math.min(Math.max(reading, min), max);
  const used = bounded - min;
  const over = reading > max;
  // At least 4% of the track, so a small excess still shows past the end mark.
  const scale = over ? Math.max(reading - min, (max - min) * 1.04) : max - min;
  const position = (amount: number) =>
    scale > 0 ? (Math.max(0, Math.min(amount, scale)) / scale) * 100 : 0;
  const trackEnd = position(max - min);
  const endLabel = end ?? (over ? formatReading(max) : undefined);
  const hasEnd = endLabel !== undefined;
  const amount = formatReading(reading);
  const limit = formatReading(max);
  const formatted = t("ui.primitives.meterGauge.of", {
    value: amount,
    max: limit,
  });
  const visibleLabel =
    label ??
    t.rich("ui.primitives.meterGauge.reading", {
      value: amount,
      max: limit,
      strong: (chunks) => <strong>{chunks}</strong>,
    });
  const spokenValue = typeof label === "string" ? label : formatted;
  const spoken =
    valueText ??
    (typeof context === "string" && context
      ? t("ui.primitives.meterGauge.spokenWithContext", {
          value: spokenValue,
          context,
        })
      : spokenValue);

  const labels: PositionedTick[] = ticks
    .filter(
      (tick) =>
        Number.isFinite(tick.value) && tick.value >= min && tick.value <= max,
    )
    .map((tick) => ({
      position: position(tick.value - min),
      label: tick.label,
    }));
  if (hasEnd) labels.push({ position: trackEnd, label: endLabel, end: true });
  labels.sort(
    (a, b) =>
      a.position - b.position ||
      Number(Boolean(a.end)) - Number(Boolean(b.end)),
  );
  const descriptions = labels.map((tick) => tick.label).filter(Boolean);
  const marks: MeterMark[] = [];
  const split = !draft && !over ? (segments ?? []) : [];
  if (!draft) {
    let offset = 0;
    for (const segment of split) {
      const part = Math.min(segment.value, used - offset);
      if (!Number.isFinite(part) || part <= 0) continue;
      marks.push({
        key: `segment-${String(marks.length)}`,
        label: segment.label,
        detail:
          segment.detail ??
          t("ui.primitives.meterGauge.segmentDetail", {
            value: formatAmount(part),
            percent: formats.percent(part / used),
          }),
        start: position(offset),
        end: position(offset + part),
        variant: "used",
      });
      offset += part;
    }
    // Summing decimal parts can leave a remainder far below what a bar can show.
    if (used - offset > used * 1e-9) {
      marks.push({
        key: "used",
        label: usedText,
        detail: formatAmount(used - offset),
        start: position(offset),
        end: position(used),
        variant: "used",
      });
    }
    if (bounded < max) {
      marks.push({
        key: "rest",
        label: restText,
        detail: formatAmount(max - bounded),
        start: position(used),
        end: trackEnd,
        variant: "rest",
      });
    }
    if (over) {
      marks.push({
        key: "over",
        label: overText,
        detail: formatAmount(reading - max),
        start: trackEnd,
        end: 100,
        variant: "over",
      });
    }
  }

  const tickMarks = labels.map((tick) => (
    <span
      key={`${String(tick.position)}-${tick.label}-${tick.end ? "end" : "tick"}`}
      aria-hidden="true"
      className={styles.tick}
      data-end={tick.end || undefined}
      data-edge={
        tick.position === 100
          ? "end"
          : tick.position === 0
            ? "start"
            : undefined
      }
      style={
        {
          "--meter-tick-position": `${String(tick.position)}%`,
        } as CSSProperties
      }
    />
  ));
  const bar = marks.length ? (
    <MeterMarks
      name={t("ui.primitives.meterGauge.breakdown", { name })}
      marks={marks}
      hasEnd={hasEnd}
    >
      {tickMarks}
    </MeterMarks>
  ) : (
    <div className={styles.bar} aria-hidden="true">
      {draft && <span className={styles.draft} />}
      {tickMarks}
    </div>
  );
  const valueLabel = visibleLabel !== false && (
    <span
      className={styles.reading}
      aria-hidden="true"
      style={
        labelWidth === undefined
          ? undefined
          : ({
              "--meter-label-width": `${String(labelWidth)}ch`,
            } as CSSProperties)
      }
    >
      {visibleLabel}
    </span>
  );
  const contextLabel = context && (
    <span className={styles.context} aria-hidden="true">
      {context}
    </span>
  );

  return (
    <div
      className={cx(styles.gauge, className)}
      data-variant={form}
      data-stale={stale || undefined}
    >
      <UiMeter
        min={min}
        max={max}
        value={reading}
        aria-label={name}
        aria-describedby={descriptions.length ? descriptionId : undefined}
        className={styles.hidden}
        getValueLabel={() => spoken}
        render={<meter min={min} max={max} value={bounded} />}
      />
      {descriptions.length > 0 && (
        <span className={styles.hidden} id={descriptionId}>
          {formats.list(descriptions, "comma")}
        </span>
      )}
      {form === "right" ? (
        <div className={styles.row}>
          {bar}
          {valueLabel}
          {contextLabel}
        </div>
      ) : (
        <>
          {(visibleLabel !== false || context) && (
            <div className={styles.heading}>
              {valueLabel}
              {contextLabel}
            </div>
          )}
          {bar}
          {descriptions.length > 0 && (
            <MeterTickLabels labels={labels.filter((tick) => tick.label)} />
          )}
          {!draft && segments?.length && segmentLabels ? (
            <p
              className={styles.segmentLabels}
              aria-hidden={split.length > 0 || undefined}
            >
              {segments.map((segment, index) => (
                <span
                  key={`${String(index)}-${segment.label}`}
                  data-zero={!segment.value || undefined}
                >
                  {t.rich("ui.primitives.meterGauge.segmentItem", {
                    value: formatReading(segment.value),
                    label:
                      !keepLabelCase && /^[A-Z][a-z]/.test(segment.label)
                        ? segment.label.charAt(0).toLowerCase() +
                          segment.label.slice(1)
                        : segment.label,
                    strong: (chunks) => <strong>{chunks}</strong>,
                  })}
                </span>
              ))}
            </p>
          ) : null}
        </>
      )}
    </div>
  );
}
