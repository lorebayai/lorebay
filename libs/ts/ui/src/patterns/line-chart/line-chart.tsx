"use client";

import { useTranslations } from "#translator";
import {
  useLayoutEffect,
  useRef,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useFormats } from "../../format";
import { MeterGauge, type MeterTick } from "../../primitives/meter";
import { cx } from "../../styles/cx";
import { FigureMark, FigureMarks } from "../figure";
import {
  lineChartValues,
  type LineChartData,
  type LineChartReference,
} from "./line-chart-data";
import styles from "./line-chart.module.css";

export interface LineChartMeterOptions {
  max?: number;
  of?: string;
  context?: string;
  ticks?: readonly MeterTick[];
  end?: string;
  usedLabel?: string;
}

export interface LineChartProps extends LineChartData {
  variant?: "line" | "compact" | "meter";
  step?: boolean;
  endDate?: string;
  end?: { value?: string; label?: string };
  endPosition?: "auto" | "above" | "below";
  references?: readonly LineChartReference[];
  min?: number;
  max?: number;
  /** Shades the area under the line; on by default. */
  wash?: boolean;
  /** With no points, "references" draws the reference lines alone in place of the draft. */
  empty?: "draft" | "references";
  className?: string;
  meter?: LineChartMeterOptions;
}

const draftPath = "M0,78 L17,62 L33,70 L50,44 L67,52 L83,28 L100,36";
const percent = (value: number) => `${value.toFixed(4)}%`;

function position(x: number, y: number, width = 0): CSSProperties {
  return {
    "--point-x": percent(x),
    "--point-y": percent(y),
    "--point-width": percent(width),
  } as CSSProperties;
}

export function LineChartDraft() {
  return (
    <svg
      className={styles.draft}
      viewBox="0 0 100 100"
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      <line className={styles.baseline} x1="0" x2="100" y1="99" y2="99" />
      <path className={styles.draftLine} d={draftPath} />
    </svg>
  );
}

function PlotLabel({
  className,
  x = 0,
  y = 0,
  secondary,
  endPlacement,
  children,
}: {
  className?: string;
  x?: number;
  y?: number;
  secondary?: boolean;
  endPlacement?: "above" | "below";
  children: ReactNode;
}) {
  return (
    <span
      className={cx(styles.label, className)}
      dir="auto"
      data-chart-label=""
      data-secondary={secondary || undefined}
      data-end-placement={endPlacement}
      style={position(x, y)}
    >
      {children}
    </span>
  );
}

function fitLabels(host: HTMLDivElement) {
  const labels = [...host.querySelectorAll<HTMLElement>("[data-chart-label]")];
  const bounds = host.getBoundingClientRect();
  if (!bounds.width) return;

  for (const label of labels) {
    label.style.translate = "";
    label.removeAttribute("data-collides");
    label.removeAttribute("data-below");
  }

  const marks = [
    ...host.querySelectorAll<HTMLElement>("[data-figure-anchor]"),
  ].map((mark) => mark.getBoundingClientRect());
  for (const label of labels) {
    if (!label.classList.contains(styles.referenceLabel ?? "")) continue;
    const box = label.getBoundingClientRect();
    const covered = marks.some(
      (mark) =>
        box.left < mark.right &&
        box.right > mark.left &&
        box.top < mark.bottom &&
        box.bottom > mark.top,
    );
    if (covered) label.setAttribute("data-below", "");
  }

  const belowEndpoint = labels.find(
    (label) => label.dataset.endPlacement === "below",
  );
  if (belowEndpoint?.parentElement) {
    belowEndpoint.removeAttribute("data-fit-above");
    belowEndpoint.toggleAttribute(
      "data-fit-above",
      belowEndpoint.getBoundingClientRect().bottom >
        belowEndpoint.parentElement.getBoundingClientRect().bottom,
    );
  }

  const boxes = labels.map((label) => {
    const box = label.getBoundingClientRect();
    const shift = Math.max(
      bounds.left - box.left,
      Math.min(0, bounds.right - box.right),
    );
    if (shift) label.style.translate = `${String(shift)}px 0`;
    return {
      label,
      left: box.left + shift,
      right: box.right + shift,
      top: box.top,
      bottom: box.bottom,
    };
  });
  const kept = boxes.filter(
    ({ label }) => !label.hasAttribute("data-secondary"),
  );
  for (const box of boxes) {
    if (!box.label.hasAttribute("data-secondary")) continue;
    const collides = kept.some(
      (other) =>
        box.left < other.right + 6 &&
        box.right + 6 > other.left &&
        box.top < other.bottom &&
        box.bottom > other.top,
    );
    if (collides) box.label.setAttribute("data-collides", "");
    else kept.push(box);
  }
}

const markRank = (mark: HTMLElement) =>
  mark.hasAttribute("data-emphasis")
    ? 0
    : mark.hasAttribute("data-end")
      ? 1
      : 2;

const center = (box: DOMRect) => ({
  x: box.left + box.width / 2,
  y: box.top + box.height / 2,
});

// Neither the emphasized nor the latest mark ever thins, so when they would overlap
// the older one moves back until its surface ring clears the latest one.
function separateProtected(host: HTMLDivElement) {
  const older = host.querySelector<HTMLElement>(
    "[data-point-mark][data-emphasis]:not([data-end])",
  );
  const guide = host.querySelector<HTMLElement>(
    "[data-figure-anchor][data-emphasis]",
  )?.parentElement;
  const latest = host.querySelector<HTMLElement>("[data-point-mark][data-end]");
  older?.style.removeProperty("translate");
  guide?.style.removeProperty("translate");
  if (!older || !latest) return;
  const olderBox = older.getBoundingClientRect();
  const latestBox = latest.getBoundingClientRect();
  const ring =
    Number.parseFloat(
      getComputedStyle(older).getPropertyValue("--space-focus-ring"),
    ) || 0;
  const apart = (olderBox.width + latestBox.width) / 2 + ring;
  const from = center(olderBox);
  const to = center(latestBox);
  const across = Math.abs(to.y - from.y);
  if (Math.hypot(to.x - from.x, across) >= apart) return;
  const shift = `${String(to.x - from.x - Math.sqrt(apart ** 2 - across ** 2))}px 0`;
  older.style.translate = shift;
  if (guide) guide.style.translate = shift;
}

// An overlapped mark reads as neither solid nor hollow, so marks that would overlap
// a kept one go unpainted, newest kept first; each stays focusable and in the table.
function thinMarks(host: HTMLDivElement) {
  const marks = [...host.querySelectorAll<HTMLElement>("[data-point-mark]")];
  for (const mark of marks) mark.removeAttribute("data-thinned");
  const placed = marks
    .map((mark, order) => {
      const box = mark.getBoundingClientRect();
      return {
        mark,
        order,
        rank: markRank(mark),
        ...center(box),
        radius: box.width / 2,
      };
    })
    .sort(
      (first, second) => first.rank - second.rank || second.order - first.order,
    );
  const kept: typeof placed = [];
  for (const mark of placed) {
    const overlaps = kept.some(
      (other) =>
        Math.hypot(mark.x - other.x, mark.y - other.y) <
        mark.radius + other.radius,
    );
    if (overlaps && mark.rank > 1) mark.mark.setAttribute("data-thinned", "");
    else kept.push(mark);
  }
}

function verticalScale(
  values: readonly number[],
  min: number | undefined,
  max: number | undefined,
) {
  const lower = min ?? Math.min(0, ...values) * 1.12;
  const upper = max != null && max > lower ? max : Math.max(...values) * 1.12;
  const y = (value: number) =>
    100 - ((value - lower) / (upper - lower || 1)) * 100;
  return { y, zero: Math.min(100, Math.max(0, y(0))) };
}

function ReferenceLines({
  references,
  y,
}: {
  references: readonly LineChartReference[];
  y: (value: number) => number;
}) {
  return references.map(({ id, value, tone }) => (
    <line
      key={id}
      className={styles.reference}
      data-tone={tone}
      x1="0"
      x2="100"
      y1={y(value)}
      y2={y(value)}
    />
  ));
}

function ReferenceLabels({
  references,
  y,
}: {
  references: readonly LineChartReference[];
  y: (value: number) => number;
}) {
  return references.map(({ id, value, label }) => (
    <PlotLabel
      key={id}
      className={styles.referenceLabel}
      y={y(value)}
      secondary
    >
      {label}
    </PlotLabel>
  ));
}

function ReferencesOnly({
  name,
  references,
  min,
  max,
  className,
}: Pick<LineChartProps, "name" | "min" | "max" | "className"> & {
  references: readonly LineChartReference[];
}) {
  const t = useTranslations();
  const { y } = verticalScale(
    references.map(({ value }) => value),
    min,
    max,
  );
  return (
    <div
      className={cx(styles.chart, className)}
      role="img"
      aria-label={t("ui.patterns.lineChart.empty", { name })}
      aria-description={references.map(({ label }) => label).join(". ")}
    >
      <div className={styles.plot} dir="ltr">
        <svg
          className={styles.artwork}
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <ReferenceLines references={references} y={y} />
        </svg>
        <div className={styles.labels} aria-hidden="true">
          <ReferenceLabels references={references} y={y} />
        </div>
      </div>
    </div>
  );
}

function LinePlot({
  data,
  latest,
}: {
  data: LineChartProps;
  latest: LineChartData["points"][number];
}) {
  const {
    name,
    points,
    projection = [],
    pace,
    references = [],
    variant = "line",
    step = false,
    min,
    max,
    wash = true,
    endDate,
    end,
    endPosition = "auto",
    className,
  } = data;
  const labelsRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const host = labelsRef.current;
    if (!host) return;
    const measure = () => {
      separateProtected(host);
      thinMarks(host);
      fitLabels(host);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(host);
    for (const label of host.querySelectorAll("[data-chart-label]")) {
      observer.observe(label);
    }
    measure();
    return () => {
      observer.disconnect();
    };
  }, [data]);

  const t = useTranslations();
  const { number } = useFormats();
  const {
    fractionAt,
    paceAt,
    nowLabel,
    measuredLabel,
    pointValue,
    formatLabel,
  } = lineChartValues(data, {
    nowLabel: t("ui.patterns.lineChart.today"),
    lowerNowLabel: t("ui.patterns.lineChart.todayLower"),
    formatValue: (value) => number(value, { maximumFractionDigits: 2 }),
  });
  const last = points.length - 1;
  const values = [
    ...points.map(({ value }) => value),
    ...projection.map(({ value }) => value),
    ...references.map(({ value }) => value),
    pace?.value ?? 0,
  ];
  const { y, zero } = verticalScale(values, min, max);
  const x = (index: number) => fractionAt(index) * 100;
  const marked = [...points, ...projection];
  const edge = (index: number) =>
    index <= 0
      ? 0
      : index >= marked.length
        ? 100
        : (x(index - 1) + x(index)) / 2;
  const paceNow = paceAt(last);
  const endValue = end?.value ?? formatLabel(latest.value);
  const below =
    endPosition === "below" ||
    (endPosition === "auto" &&
      (projection.length > 0 || (pace && latest.value < paceNow)));
  const compact = variant === "compact";
  const atEnd = fractionAt(last) >= 1;
  const firstDate = points[0]?.label;
  const rightDate =
    atEnd && nowLabel
      ? nowLabel
      : (endDate ?? projection.at(-1)?.label ?? latest.label);

  const measuredPath = points
    .map(({ value }, index) => {
      const horizontal = x(index).toFixed(2);
      const vertical = y(value).toFixed(2);
      if (index === 0) return `M${horizontal},${vertical}`;
      return step ? `H${horizontal}V${vertical}` : `L${horizontal},${vertical}`;
    })
    .join("");
  const projectionPath = projection
    .map(
      ({ value }, index) =>
        `L${x(points.length + index).toFixed(2)},${y(value).toFixed(2)}`,
    )
    .join("");
  const guideLabels = [
    pace?.label,
    ...references.map(({ label }) => label),
  ].filter(Boolean);

  const chartName =
    endValue && end?.label
      ? t("ui.patterns.lineChart.nameWithValueAndLabel", {
          name,
          value: endValue,
          label: end.label,
        })
      : endValue || end?.label
        ? t("ui.patterns.lineChart.nameWithValue", {
            name,
            value: endValue || end?.label || "",
          })
        : name;

  return (
    <FigureMarks
      name={chartName}
      initialMark={latest.id}
      dimNeighbors={false}
      className={cx(styles.chart, className)}
      data-variant={variant}
      aria-description={guideLabels.join(". ") || undefined}
    >
      <div ref={labelsRef}>
        <div className={styles.plot} dir="ltr">
          <svg
            className={styles.artwork}
            viewBox="0 0 100 100"
            preserveAspectRatio="none"
            aria-hidden="true"
          >
            <line
              className={styles.baseline}
              x1="0"
              x2="100"
              y1={zero}
              y2={zero}
            />
            {wash && (
              <path
                className={styles.wash}
                d={`${measuredPath}L${x(last).toFixed(2)},${zero.toFixed(2)}L0,${zero.toFixed(2)}Z`}
              />
            )}
            <ReferenceLines references={references} y={y} />
            {pace && (
              <line
                className={styles.pace}
                x1="0"
                x2="100"
                y1={zero}
                y2={y(pace.value)}
              />
            )}
            <path className={styles.series} d={measuredPath} />
            {projectionPath && (
              <path
                className={styles.projection}
                d={`M${x(last).toFixed(2)},${y(latest.value).toFixed(2)}${projectionPath}`}
              />
            )}
          </svg>
          {marked.map((point, index) => {
            const projected = index > last;
            const left = edge(index);
            const right = edge(index + 1);
            const date = projected
              ? t("ui.patterns.lineChart.projected", { period: point.label })
              : measuredLabel(point, index);
            const label = pace
              ? t("ui.patterns.lineChart.withPace", {
                  date,
                  pace: formatLabel(paceAt(index)),
                })
              : date;
            return (
              <FigureMark
                key={point.id}
                value={point.id}
                label={label}
                detail={pointValue(point)}
                aria-label={projected ? undefined : point.name}
                className={styles.hit}
                style={position(left, y(point.value), right - left)}
              >
                <span
                  className={styles.crosshair}
                  style={position(
                    ((x(index) - left) / (right - left)) * 100,
                    y(point.value),
                  )}
                  aria-hidden="true"
                >
                  <span
                    className={styles.anchor}
                    data-figure-anchor=""
                    data-mark={projected ? undefined : point.mark}
                    data-emphasis={(!projected && point.emphasis) || undefined}
                  />
                </span>
              </FigureMark>
            );
          })}
          {points
            .slice(0, last)
            .map(
              (point, index) =>
                point.mark && (
                  <span
                    key={point.id}
                    className={styles.point}
                    data-point-mark=""
                    data-mark={point.mark}
                    data-emphasis={point.emphasis || undefined}
                    style={position(x(index), y(point.value))}
                    aria-hidden="true"
                  />
                ),
            )}
          <span
            className={styles.endDot}
            data-point-mark=""
            data-end=""
            data-mark={latest.mark}
            data-emphasis={latest.emphasis || undefined}
            style={position(x(last), y(latest.value))}
            aria-hidden="true"
          />
          <div className={styles.labels} aria-hidden="true">
            <PlotLabel
              className={styles.endLabel}
              endPlacement={below ? "below" : "above"}
              x={x(last)}
              y={y(latest.value)}
            >
              {endValue && <b>{endValue}</b>}
              {end?.label}
            </PlotLabel>
            {pace && (
              <PlotLabel className={styles.paceEnd} y={y(pace.value)}>
                {pace.label}
              </PlotLabel>
            )}
            {pace && !atEnd && (
              <span
                className={styles.paceDot}
                style={position(x(last), y(paceNow))}
                aria-hidden="true"
              />
            )}
            {pace && !atEnd && !compact && (
              <PlotLabel
                className={styles.paceNow}
                x={x(last)}
                y={y(paceNow)}
                secondary
              >
                {t("ui.patterns.lineChart.pace", {
                  pace: formatLabel(paceNow),
                })}
              </PlotLabel>
            )}
            <ReferenceLabels references={references} y={y} />
          </div>
        </div>
        <div className={styles.axis} dir="ltr" aria-hidden="true">
          <PlotLabel className={styles.firstTick}>{firstDate}</PlotLabel>
          {!atEnd && !compact && (
            <PlotLabel className={styles.nowTick} x={x(last)} secondary>
              {nowLabel || latest.label}
            </PlotLabel>
          )}
          <PlotLabel className={styles.lastTick} x={100}>
            {rightDate}
          </PlotLabel>
        </div>
      </div>
    </FigureMarks>
  );
}

export function LineChart(data: LineChartProps) {
  const {
    name,
    points,
    pace,
    references = [],
    className,
    variant = "line",
    meter,
  } = data;
  const t = useTranslations();
  const { number } = useFormats();
  const latest = points.at(-1);
  if (!latest && data.empty === "references" && references.length > 0) {
    return (
      <ReferencesOnly
        name={name}
        references={references}
        min={data.min}
        max={data.max}
        className={className}
      />
    );
  }
  if (!latest) {
    return (
      <div
        className={cx(styles.chart, styles.empty, className)}
        role="img"
        aria-label={t("ui.patterns.lineChart.empty", { name })}
      >
        <LineChartDraft />
      </div>
    );
  }

  if (variant === "meter") {
    const { formatValue, formatLabel, paceAt, nowLabel, measuredLabel } =
      lineChartValues(data, {
        nowLabel: t("ui.patterns.lineChart.today"),
        lowerNowLabel: t("ui.patterns.lineChart.todayLower"),
        formatValue: (value) => number(value, { maximumFractionDigits: 2 }),
      });
    const limit =
      meter?.max ??
      pace?.value ??
      Math.max(
        1,
        ...references.map(({ value }) => value),
        ...points.map(({ value }) => value),
      );
    const current = formatLabel(latest.value);
    const meterOf = meter?.of;
    const context = meter?.context ?? data.end?.label;
    const paceNow = paceAt(points.length - 1);
    const ticks =
      meter?.ticks ??
      (pace
        ? [
            {
              value: paceNow,
              label: nowLabel
                ? t("ui.patterns.lineChart.nowPace", {
                    label: nowLabel,
                    pace: formatLabel(paceNow),
                  })
                : t("ui.patterns.lineChart.paceLabel", {
                    pace: formatLabel(paceNow),
                  }),
            },
          ]
        : references.filter(({ value }) => value < limit));
    const meterValue = meterOf
      ? t("ui.patterns.lineChart.meterValueOverride", {
          current,
          of: meterOf,
        })
      : t("ui.patterns.lineChart.meterValue", {
          current,
          limit: formatLabel(limit),
        });
    return (
      <div className={className} data-variant={variant}>
        <MeterGauge
          name={name}
          value={latest.value}
          max={limit}
          formatValue={formatValue}
          formatLabel={formatLabel}
          label={
            meterOf ? (
              <>
                <strong>{current}</strong> {meterOf}
              </>
            ) : (
              t.rich("ui.patterns.lineChart.meterLabel", {
                current,
                limit: formatLabel(limit),
                strong: (chunks) => <strong>{chunks}</strong>,
              })
            )
          }
          context={context}
          valueText={[meterValue, context].filter(Boolean).join(". ")}
          ticks={ticks}
          end={meter?.end ?? pace?.label}
          usedLabel={
            meter?.usedLabel ?? measuredLabel(latest, points.length - 1)
          }
        />
      </div>
    );
  }

  return <LinePlot data={data} latest={latest} />;
}
