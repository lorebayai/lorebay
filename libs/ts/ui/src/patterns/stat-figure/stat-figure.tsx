"use client";

import { useTranslations } from "#translator";
import type { PartProps } from "@ui-sdk/react/primitive";
import type { CSSProperties, ReactNode } from "react";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import { Figure, FigureMark, FigureMarks, type FigureState } from "../figure";
import styles from "./stat-figure.module.css";

export interface StatFigureItem {
  value: string;
  label: string;
}

export interface StatFigurePoint {
  id: string;
  label: string;
  value: number;
  formattedValue: string;
}

export interface StatFigureTrend {
  name: string;
  /** Points run from oldest to newest, with finite values. */
  points: readonly StatFigurePoint[];
  latestLabel?: string;
}

type StatFigurePresentation =
  | ({ variant?: "rule" } & StatFigureItem)
  | { variant: "pair"; items: readonly [StatFigureItem, StatFigureItem] }
  | ({ variant: "trend"; trend: StatFigureTrend } & StatFigureItem);

type StatFigureBaseProps = Omit<
  PartProps<"figure">,
  "children" | "className"
> & {
  name: string;
  comparison?: string;
  state?: Extract<FigureState, { kind: "ready" | "stale" }>;
  className?: string;
};

export type StatFigureProps = StatFigureBaseProps & StatFigurePresentation;

const plotWidth = 96;
const plotHeight = 32;
const plotInset = 5;

function percent(ratio: number) {
  return `${String(ratio * 100)}%`;
}

function Trend({ name, points, latestLabel }: StatFigureTrend) {
  const t = useTranslations();
  const latest = points.at(-1);
  if (!latest) return null;

  const values = points.map(({ value }) => value);
  const min = Math.min(...values);
  const max = Math.max(...values);
  const step = (plotWidth - 2 * plotInset) / Math.max(1, points.length - 1);
  const plotted = points.map((point, index) => ({
    ...point,
    x: points.length === 1 ? plotWidth / 2 : plotInset + index * step,
    y:
      plotHeight -
      plotInset -
      ((point.value - min) / (max - min || 1)) * (plotHeight - 2 * plotInset),
  }));
  const endpoint = plotted.at(-1);

  return (
    <>
      <FigureMarks
        name={name}
        className={styles.trend}
        initialMark={latest.id}
        dimNeighbors={false}
      >
        <svg
          className={styles.line}
          viewBox={`0 0 ${String(plotWidth)} ${String(plotHeight)}`}
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <polyline
            points={plotted
              .map(({ x, y }) => `${x.toFixed(1)},${y.toFixed(1)}`)
              .join(" ")}
          />
          {endpoint && <circle cx={endpoint.x} cy={endpoint.y} r="4" />}
        </svg>
        {plotted.map(({ id, x, y, label, formattedValue }, index) => {
          const left = index === 0 ? 0 : x - step / 2;
          const right = index === plotted.length - 1 ? plotWidth : x + step / 2;
          return (
            <FigureMark
              key={id}
              value={id}
              label={id === latest.id ? (latestLabel ?? label) : label}
              detail={formattedValue}
              className={styles.hit}
              style={
                {
                  left: percent(left / plotWidth),
                  width: percent((right - left) / plotWidth),
                  "--point-x": percent((x - left) / (right - left)),
                  "--point-y": percent(y / plotHeight),
                } as CSSProperties
              }
            >
              <span
                className={styles.point}
                data-figure-anchor=""
                aria-hidden="true"
              />
            </FigureMark>
          );
        })}
      </FigureMarks>
      <VisuallyHidden render={<table />}>
        <thead>
          <tr>
            <th scope="col">{t("ui.patterns.statFigure.dayColumn")}</th>
            <th scope="col">{name}</th>
          </tr>
        </thead>
        <tbody>
          {points.map(({ id, label, formattedValue }) => (
            <tr key={id}>
              <th scope="row">{label}</th>
              <td>{formattedValue}</td>
            </tr>
          ))}
        </tbody>
      </VisuallyHidden>
    </>
  );
}

function Stat({ value, label }: StatFigureItem) {
  return (
    <div className={styles.stat}>
      <span className={styles.value} data-figure-value="">
        {value}
      </span>
      <span className={styles.label}>{label}</span>
    </div>
  );
}

function StatLayout({
  className,
  comparison,
  variant,
  children,
  ...props
}: StatFigureBaseProps & {
  variant: NonNullable<StatFigurePresentation["variant"]>;
  children: ReactNode;
}) {
  return (
    <Figure {...props} className={cx(styles.figure, className)}>
      <div className={styles.layout} data-variant={variant}>
        {children}
        {comparison && <p className={styles.comparison}>{comparison}</p>}
      </div>
    </Figure>
  );
}

export function StatFigure(props: StatFigureProps) {
  switch (props.variant) {
    case "pair": {
      const { items, ...layout } = props;
      return (
        <StatLayout {...layout}>
          <div className={styles.pair}>
            <Stat {...items[0]} />
            <Stat {...items[1]} />
          </div>
        </StatLayout>
      );
    }
    case "trend": {
      const { value, label, trend, ...layout } = props;
      return (
        <StatLayout {...layout}>
          <Stat value={value} label={label} />
          <Trend {...trend} />
        </StatLayout>
      );
    }
    default: {
      const { value, label, ...layout } = props;
      return (
        <StatLayout {...layout} variant="rule">
          <Stat value={value} label={label} />
        </StatLayout>
      );
    }
  }
}
