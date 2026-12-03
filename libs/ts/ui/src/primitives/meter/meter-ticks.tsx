"use client";

import { useLayoutEffect, useRef } from "react";
import styles from "./meter-gauge.module.css";

export interface MeterTick {
  value: number;
  label: string;
}

export interface PositionedTick {
  position: number;
  label: string;
  end?: boolean;
}

function fitTicks(host: HTMLDivElement, labels: readonly PositionedTick[]) {
  const width = host.clientWidth;
  if (!width) return;

  const style = getComputedStyle(host);
  const gap = Number.parseFloat(style.columnGap);
  const offset = Number.parseFloat(
    style.getPropertyValue("--meter-tick-offset"),
  );
  const rowHeight = Number.parseFloat(style.lineHeight);
  const items = labels.flatMap(({ position, end }, index) => {
    const element = host.children.item(index);
    if (!(element instanceof HTMLElement)) return [];
    return [
      {
        element,
        x: (position / 100) * width,
        width: element.offsetWidth,
        rows: Math.ceil(element.offsetHeight / rowHeight),
        end,
      },
    ];
  });

  const placed: {
    x: number;
    start: number;
    end: number;
    row: number;
    rows: number;
  }[] = [];
  let rowCount = 0;
  for (const [index, item] of items.entries()) {
    const after = item.x + offset;
    const before = item.x - offset - item.width;
    const candidates = (item.end ? [before, after] : [after, before]).filter(
      (start) => start >= 0 && start + item.width <= width,
    );
    const fallback = Math.max(0, Math.min(width - item.width, after));
    const laterTicks = items.slice(index + 1);

    // Prefer the first row without a collision with text or a neighboring leader.
    let row = 0;
    let start: number | undefined;
    for (; row <= rowCount && start === undefined; row++) {
      const fitting = (candidates.length ? candidates : [fallback]).filter(
        (left) => {
          const right = left + item.width;
          return placed.every((label) => {
            if (row < label.row + label.rows && row + item.rows > label.row) {
              return right + gap <= label.start || left >= label.end + gap;
            }
            if (label.row > row)
              return label.x < left - offset || label.x > right + offset;
            return item.x < label.start - offset || item.x > label.end + offset;
          });
        },
      );
      // Reserve space for later leaders when another position fits on this row.
      start =
        fitting.find((left) =>
          laterTicks.every(
            ({ x }) => x < left - offset || x > left + item.width + offset,
          ),
        ) ?? fitting[0];
    }

    const labelRow = start === undefined ? rowCount : row - 1;
    const left = start ?? candidates[0] ?? fallback;
    rowCount = Math.max(rowCount, labelRow + item.rows);
    placed.push({
      x: item.x,
      start: left,
      end: left + item.width,
      row: labelRow,
      rows: item.rows,
    });
    item.element.style.insetInlineStart = `${String(left)}px`;
    item.element.style.insetBlockStart = `${String(labelRow * rowHeight)}px`;
    item.element.style.setProperty(
      "--meter-leader-position",
      `${String(item.x - left)}px`,
    );
    item.element.style.setProperty(
      "--meter-leader-rise",
      `${String(labelRow * rowHeight)}px`,
    );
  }
  host.style.blockSize = `${String(rowCount * rowHeight)}px`;
}

export function MeterTickLabels({
  labels,
}: {
  labels: readonly PositionedTick[];
}) {
  const ref = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const host = ref.current;
    if (!host) return;
    const fit = () => {
      fitTicks(host, labels);
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(host);
    for (const label of host.children) observer.observe(label);
    return () => {
      observer.disconnect();
    };
  }, [labels]);

  return (
    <div className={styles.tickLabels} aria-hidden="true" ref={ref}>
      {labels.map((label) => (
        <span
          key={`${String(label.position)}-${label.label}-${label.end ? "end" : "tick"}`}
          className={styles.tickLabel}
        >
          {label.label}
        </span>
      ))}
    </div>
  );
}
