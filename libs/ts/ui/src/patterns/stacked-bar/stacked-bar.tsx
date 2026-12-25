"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useLayoutEffect, useRef, type CSSProperties } from "react";
import { useFormats } from "../../format";
import { cx } from "../../styles/cx";
import { FigureMark, FigureMarks } from "../figure";
import styles from "./stacked-bar.module.css";

export type StackedBarTone =
  "info" | "success" | "warning" | "danger" | "neutral";

export interface StackedBarPart {
  id: string;
  label: string;
  /** Number of items. Use a nonnegative whole number. */
  count: number;
  tone?: StackedBarTone;
}

export type StackedBarProps = Omit<
  PartProps<"div">,
  "children" | "className"
> & {
  className?: string;
  name: string;
  parts: readonly StackedBarPart[];
  size?: "thin" | "tall";
  variant?: "kind" | "state";
  legend?: boolean;
  /** Auto draws at most 40 cells. Pass false to always show proportions. */
  cells?: "auto" | false;
  /** Counts above this value display as the cap followed by a plus sign. */
  cap?: number;
  /** Highlights a painted part by ID until the viewer inspects another mark. */
  highlightedPartId?: string;
};

function sentenceCase(label: string, locale: string) {
  return locale.startsWith("en")
    ? label.charAt(0).toUpperCase() + label.slice(1)
    : label;
}

function legendCase(label: string, locale: string) {
  return locale.startsWith("en") && /^[A-Z][a-z]/.test(label)
    ? label.charAt(0).toLowerCase() + label.slice(1)
    : label;
}

function fitTallLabels(track: HTMLElement, under: HTMLElement | null) {
  const bounds = track.getBoundingClientRect();
  const trackStyle = getComputedStyle(track);
  const rtl = trackStyle.direction === "rtl";
  const gap = parseFloat(
    trackStyle.getPropertyValue("--stacked-bar-label-size"),
  );
  const labels = under ? (Array.from(under.children) as HTMLElement[]) : [];
  const marks = track.querySelectorAll<HTMLElement>("[data-figure-anchor]");
  const fitting = Array.from(marks, (mark) => {
    const text = mark.firstElementChild as HTMLElement;
    const count = text.firstElementChild as HTMLElement;
    const padding = parseFloat(getComputedStyle(text).paddingInlineStart);
    const block = mark.getBoundingClientRect();
    const position = rtl
      ? bounds.right - block.right
      : block.left - bounds.left;
    const countFits =
      count.getBoundingClientRect().width + 2 * padding <= block.width;
    const labelFits =
      text.getBoundingClientRect().width + padding <= block.width;
    return {
      mark,
      position,
      fit: labelFits ? "inside" : countFits ? "count" : "below",
    };
  });

  fitting.forEach(({ mark, fit }, index) => {
    mark.dataset.fit = fit;
    const label = labels[index];
    if (label) label.dataset.fit = fit;
  });
  if (!under) return;
  under.hidden = fitting.every(({ fit }) => fit === "inside");
  if (under.hidden) return;

  const rows: { end: number; height: number }[] = [];
  const positioned = labels.flatMap((label, index) => {
    const item = fitting[index];
    if (!item || item.fit === "inside") return [];
    const { width, height } = label.getBoundingClientRect();
    const start = Math.max(0, Math.min(item.position, bounds.width - width));
    let row = rows.findIndex(({ end }) => start >= end + gap);
    if (row < 0) row = rows.push({ end: 0, height: 0 }) - 1;
    rows[row] = {
      end: start + width,
      height: Math.max(rows[row]?.height ?? 0, height),
    };
    return [{ label, start, row }];
  });

  let height = 0;
  const tops = rows.map((row) => {
    const top = height;
    height += row.height;
    return top;
  });
  for (const { label, start, row } of positioned) {
    label.style.insetInlineStart = `${String(start)}px`;
    label.style.insetBlockStart = `${String(tops[row])}px`;
  }
  under.style.blockSize = `${String(height)}px`;
}

export function StackedBar({
  name,
  parts,
  size = "thin",
  variant = "kind",
  legend = true,
  cells = "auto",
  cap = Infinity,
  highlightedPartId,
  className,
  render,
  ...props
}: StackedBarProps) {
  const t = useTranslations();
  const { locale, number, percent } = useFormats();
  const track = useRef<HTMLDivElement>(null);
  const under = useRef<HTMLDivElement>(null);
  const items = parts.map((part) => ({
    ...part,
    count: Number.isFinite(part.count)
      ? Math.max(0, Math.trunc(part.count))
      : 0,
  }));
  const visible = items.filter(({ count }) => count > 0);
  const total = visible.reduce((sum, { count }) => sum + count, 0);
  const tall = size === "tall";
  const tallKind = tall && variant === "kind";
  const asCells = !tall && cells !== false && total > 0 && total <= 40;
  const highlighted = visible.some(({ id }) => id === highlightedPartId);
  const legendItems =
    tallKind && total ? items.filter(({ count }) => !count) : items;
  const displayCount = (count: number) =>
    count > cap ? `${number(cap)}+` : number(count);

  useLayoutEffect(() => {
    const element = track.current;
    if (!tall || !element) return;
    const outside = under.current;
    const fit = () => {
      fitTallLabels(element, outside);
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(element);
    for (const label of element.querySelectorAll("[data-stacked-bar-label]")) {
      observer.observe(label);
    }
    let disposed = false;
    void element.ownerDocument.fonts.ready.then(() => {
      if (!disposed) fit();
    });
    return () => {
      disposed = true;
      observer.disconnect();
    };
  }, [tall, parts, variant, legend, cap]);

  return renderElement(
    "div",
    mergeProps(
      {
        className: cx(styles.root, className),
        "data-size": size,
        "data-variant": variant,
        "data-cells": asCells || undefined,
        children: (
          <>
            {total ? (
              <FigureMarks
                ref={track}
                name={name}
                dimNeighbors={!tall}
                className={styles.track}
                data-highlight={highlighted || undefined}
                style={
                  {
                    "--part-count": visible.length,
                    "--item-count": total,
                  } as CSSProperties
                }
              >
                {visible.map(({ id, label, count, tone }, index) => {
                  const share = count / total;
                  const percentage =
                    share < 0.01
                      ? t("ui.patterns.stackedBar.lessThanOnePercent", {
                          percent: percent(0.01),
                        })
                      : percent(share);
                  return (
                    <FigureMark
                      key={id}
                      value={id}
                      label={sentenceCase(label, locale)}
                      detail={`${displayCount(count)} · ${percentage}`}
                      className={styles.segment}
                      data-tone={(variant === "state" && tone) || "info"}
                      data-first={index === 0 || undefined}
                      data-last={index === visible.length - 1 || undefined}
                      data-highlighted={id === highlightedPartId || undefined}
                      style={{ "--segment-count": count } as CSSProperties}
                    >
                      <span
                        data-figure-anchor=""
                        className={styles.fill}
                        aria-hidden="true"
                      >
                        {asCells &&
                          Array.from({ length: count }, (_, cell) => (
                            <span
                              key={`${id}:${String(cell + 1)}`}
                              className={styles.cell}
                            />
                          ))}
                        {tall && (
                          <span
                            className={styles.inside}
                            data-stacked-bar-label=""
                          >
                            <b>{displayCount(count)}</b>
                            {tallKind && (
                              <span>{legendCase(label, locale)}</span>
                            )}
                          </span>
                        )}
                      </span>
                    </FigureMark>
                  );
                })}
              </FigureMarks>
            ) : (
              <span
                className={styles.draft}
                role="img"
                aria-label={t("ui.patterns.stackedBar.empty", { name })}
              />
            )}
            {total > 0 && tallKind && legend && (
              <div ref={under} className={styles.under} aria-hidden="true">
                {visible.map(({ id, count, label }) => (
                  <span key={id} className={styles.below}>
                    <b>{displayCount(count)}</b> {legendCase(label, locale)}
                  </span>
                ))}
              </div>
            )}
            {legend && legendItems.length > 0 && (
              <div className={styles.legendClip}>
                <p
                  className={styles.legend}
                  data-names={(tall && variant === "state") || undefined}
                >
                  {legendItems.map(({ id, label, count, tone = "info" }) => (
                    <span
                      key={id}
                      className={styles.legendItem}
                      data-tone={tone}
                      data-zero={count === 0 || undefined}
                    >
                      {variant === "state" && (
                        <span className={styles.swatch} aria-hidden="true" />
                      )}
                      {(!tall || count === 0) && (
                        <>
                          <b>{displayCount(count)}</b>
                          {"\u00a0"}
                        </>
                      )}
                      {tall && variant === "state"
                        ? sentenceCase(label, locale)
                        : legendCase(label, locale)}
                    </span>
                  ))}
                </p>
              </div>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
