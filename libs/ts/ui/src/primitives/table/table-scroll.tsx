"use client";

import { useEffect, useState, type ReactNode } from "react";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import styles from "./table.module.css";
import type { TableProps } from "./table";

function fitTableScroll(element: HTMLDivElement, view: Window) {
  const style = view.getComputedStyle(element);
  const cap = Number.parseFloat(style.maxHeight);
  const borderTop = Number.parseFloat(style.borderTopWidth);
  const borderBottom = Number.parseFloat(style.borderBottomWidth);
  const scrollbar =
    element.offsetHeight - element.clientHeight - borderTop - borderBottom;
  const body = element.querySelector("tbody");
  const table = body?.closest("table");
  let height = "";

  if (
    body &&
    table &&
    table.getBoundingClientRect().height +
      borderTop +
      borderBottom +
      scrollbar >
      cap
  ) {
    const bounds = element.getBoundingClientRect();
    const text = element.ownerDocument.createTreeWalker(
      body,
      NodeFilter.SHOW_TEXT,
    );
    const range = element.ownerDocument.createRange();
    let node;
    let last = 0;
    while ((node = text.nextNode())) {
      if (!node.textContent?.trim()) continue;
      range.selectNodeContents(node);
      for (const line of range.getClientRects()) {
        if (
          !line.width ||
          !line.height ||
          line.right <= bounds.left + element.clientLeft ||
          line.left >= bounds.left + element.clientLeft + element.clientWidth
        )
          continue;
        const midpoint =
          (line.top + line.bottom) / 2 - bounds.top + element.scrollTop;
        const candidate = midpoint + borderBottom + scrollbar;
        if (candidate <= cap && candidate > last) last = candidate;
      }
    }
    if (last) height = `${String(last)}px`;
  }

  if (element.style.height !== height) element.style.height = height;
}

function useTableOverflow() {
  const [element, setElement] = useState<HTMLDivElement | null>(null);
  const [edges, setEdges] = useState<Record<string, string | undefined>>({});

  useEffect(() => {
    if (!element) return;
    const view = element.ownerDocument.defaultView;
    if (!view) return;
    let frame = 0;
    let layoutChanged = true;
    let pinnedCells = new Set<HTMLTableCellElement>();
    const measure = () => {
      view.cancelAnimationFrame(frame);
      frame = view.requestAnimationFrame(() => {
        if (layoutChanged) {
          layoutChanged = false;
          fitTableScroll(element, view);
          const nextPins = new Set<HTMLTableCellElement>();
          const table = element.querySelector("table");
          if (table && element.scrollWidth > element.clientWidth) {
            const limit = element.clientWidth / 2;
            for (const row of table.rows) {
              const cell = Array.from(row.cells).find(
                (candidate) => candidate.getClientRects().length > 0,
              );
              if (cell && cell.getBoundingClientRect().width <= limit) {
                nextPins.add(cell);
              }
            }
          }
          for (const cell of pinnedCells) {
            if (!nextPins.has(cell)) cell.removeAttribute("data-pin-cell");
          }
          for (const cell of nextPins) {
            if (!pinnedCells.has(cell)) cell.setAttribute("data-pin-cell", "");
          }
          pinnedCells = nextPins;
        }
        const offset = Math.abs(element.scrollLeft);
        // Native scroll extents, client sizes and offsets round independently.
        const inlineEnd =
          element.scrollWidth - element.clientWidth - offset > 1;
        const blockEnd =
          element.scrollHeight - element.clientHeight - element.scrollTop > 1;
        const next = {
          "data-overflow-block-start": element.scrollTop > 0 ? "" : undefined,
          "data-overflow-block-end": blockEnd ? "" : undefined,
          "data-overflow-inline-start": offset > 0 ? "" : undefined,
          "data-overflow-inline-end": inlineEnd ? "" : undefined,
          "data-pin-first": pinnedCells.size > 0 ? "" : undefined,
        };
        setEdges((previous) =>
          Object.entries(next).every(([key, value]) => previous[key] === value)
            ? previous
            : next,
        );
      });
    };
    const measureLayout = () => {
      layoutChanged = true;
      measure();
    };
    const resize = new ResizeObserver(measureLayout);
    const observe = () => {
      resize.disconnect();
      resize.observe(element);
      for (const child of element.querySelectorAll("*")) resize.observe(child);
      measureLayout();
    };
    const mutation = new MutationObserver(observe);
    mutation.observe(element, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: ["class", "style", "dir", "align", "data-align"],
    });
    element.addEventListener("scroll", measure, { passive: true });
    observe();
    return () => {
      view.cancelAnimationFrame(frame);
      resize.disconnect();
      mutation.disconnect();
      for (const cell of pinnedCells) cell.removeAttribute("data-pin-cell");
      element.removeEventListener("scroll", measure);
    };
  }, [element]);

  return { ref: setElement, edges };
}

export function TableScroll({
  label,
  variant,
  children,
}: {
  label: string;
  variant: NonNullable<TableProps["variant"]>;
  children: ReactNode;
}) {
  const { ref, edges } = useTableOverflow();
  return (
    <div className={styles.frame} data-variant={variant} {...edges}>
      <div
        {...nativeFocusOriginProps}
        ref={ref}
        className={styles.scroll}
        role="region"
        aria-label={label}
        tabIndex={0}
      >
        {children}
      </div>
      <span aria-hidden="true" className={styles.blockStart} />
      <span aria-hidden="true" className={styles.blockEnd} />
      <span aria-hidden="true" className={styles.inlineStart} />
      <span aria-hidden="true" className={styles.inlineEnd} />
    </div>
  );
}
