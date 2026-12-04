"use client";

import { Component, useRef, type ReactNode, type RefObject } from "react";
import type { FilterSelections } from "@lorebay/ui/filter-bar";

export function scrollContainer(element: HTMLElement) {
  for (
    let parent = element.parentElement;
    parent;
    parent = parent.parentElement
  ) {
    if (
      /^(auto|scroll)$/.test(getComputedStyle(parent).overflowY) &&
      parent.scrollHeight > parent.clientHeight
    )
      return parent;
  }
  return document.scrollingElement instanceof HTMLElement
    ? document.scrollingElement
    : null;
}

export function motionReduced() {
  return (
    document.documentElement.dataset.motion === "reduce" ||
    matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

export function observeMotionReduction(settle: () => void) {
  const media = matchMedia("(prefers-reduced-motion: reduce)");
  const preferenceChanged = () => {
    if (media.matches || document.documentElement.dataset.motion === "reduce")
      settle();
  };
  const observer = new MutationObserver(preferenceChanged);
  observer.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-motion"],
  });
  media.addEventListener("change", preferenceChanged);
  return () => {
    observer.disconnect();
    media.removeEventListener("change", preferenceChanged);
  };
}

export function motionDuration(style: CSSStyleDeclaration, token: string) {
  const value = style.getPropertyValue(token).trim();
  if (value.endsWith("ms")) return Number.parseFloat(value);
  if (value.endsWith("s")) return Number.parseFloat(value) * 1000;
  return 0;
}

export function sameFilters(first: FilterSelections, second: FilterSelections) {
  return [...Object.keys(first), ...Object.keys(second)].every((key) => {
    const previous = first[key] ?? [];
    const next = second[key] ?? [];
    return (
      previous.length === next.length &&
      previous.every((value, index) => value === next[index])
    );
  });
}

export function useNamedOrderMotion(order: string) {
  const list = useRef<HTMLDivElement>(null);
  const intent = useRef<string | null>(null);
  return {
    list,
    intent,
    select: (next: string) => {
      if (next !== order) intent.current = next;
    },
  };
}

type NamedOrderMotionProps = {
  list: RefObject<HTMLDivElement | null>;
  intent: RefObject<string | null>;
  rowSelector: string;
  order: string;
  query: string;
  filters: FilterSelections;
  preset?: string;
  children: ReactNode;
};
type Snapshot = {
  rows: Map<HTMLElement, DOMRect>;
  scroller: HTMLElement | null;
  scrollTop: number;
  focus: HTMLElement | null;
};
type Settlement = {
  animation: Animation;
  top: number;
  height: number;
};

export class NamedOrderMotion extends Component<NamedOrderMotionProps> {
  private settlements = new Map<HTMLElement, Settlement>();
  private stopWatching?: () => void;

  private cancel() {
    this.stopWatching?.();
    this.stopWatching = undefined;
    for (const { animation } of this.settlements.values()) animation.cancel();
    this.settlements.clear();
  }

  getSnapshotBeforeUpdate(previous: NamedOrderMotionProps) {
    const { order, query, filters, preset, list, intent, rowSelector } =
      this.props;
    if (
      previous.query !== query ||
      previous.preset !== preset ||
      !sameFilters(previous.filters, filters)
    )
      return "reset";
    if (previous.order === order) return null;
    const box = list.current;
    if (!box || intent.current !== order) return "reset";
    const scroller = scrollContainer(box);
    const active = document.activeElement;
    const rows = new Map<HTMLElement, DOMRect>();
    if (!motionReduced()) {
      for (const row of box.querySelectorAll<HTMLElement>(rowSelector)) {
        if (!row.checkVisibility({ visibilityProperty: true })) continue;
        const rect = row.getBoundingClientRect();
        if (rect.height > 0) rows.set(row, rect);
      }
    }
    return {
      rows,
      scroller,
      scrollTop: scroller?.scrollTop ?? 0,
      focus:
        active instanceof HTMLElement && box.contains(active) ? active : null,
    };
  }

  componentDidUpdate(
    _previous: NamedOrderMotionProps,
    _state: unknown,
    snapshot: Snapshot | "reset" | null,
  ) {
    const { intent, list } = this.props;
    const box = list.current;
    if (!snapshot) {
      if (!box || !this.settlements.size) return;
      const top = box.getBoundingClientRect().top;
      for (const [row, layout] of this.settlements) {
        const rect = row.getBoundingClientRect();
        const transform = getComputedStyle(row).transform;
        const offset =
          transform === "none" ? 0 : new DOMMatrixReadOnly(transform).m42;
        if (
          !box.contains(row) ||
          Math.abs(rect.top - top - offset - layout.top) >= 1 ||
          Math.abs(rect.height - layout.height) >= 1
        ) {
          this.cancel();
          return;
        }
      }
      return;
    }
    intent.current = null;
    this.cancel();
    if (snapshot === "reset" || !box) return;

    const { rows, scroller, scrollTop, focus } = snapshot;
    box.getBoundingClientRect();
    if (scroller?.isConnected && scroller.scrollTop !== scrollTop)
      scroller.scrollTop = scrollTop;
    if (focus?.isConnected && document.activeElement === document.body)
      focus.focus({ preventScroll: true });
    if (!rows.size || motionReduced()) return;

    const style = getComputedStyle(box);
    const duration = motionDuration(style, "--sort-control-reorder-size");
    if (!duration) return;
    const easing = style.getPropertyValue("--easing-in-out").trim();
    const top = box.getBoundingClientRect().top;
    const shifted = [...rows].flatMap(([row, before]) => {
      if (
        !box.contains(row) ||
        !row.checkVisibility({ visibilityProperty: true })
      )
        return [];
      const rect = row.getBoundingClientRect();
      const offset = before.top - rect.top;
      return Math.abs(offset) >= 1 ? [{ row, rect, offset }] : [];
    });
    for (const { row, rect, offset } of shifted) {
      const animation = row.animate(
        [
          { transform: `translateY(${String(offset)}px)` },
          { transform: "none" },
        ],
        { duration, easing },
      );
      this.settlements.set(row, {
        animation,
        top: rect.top - top,
        height: rect.height,
      });
      animation.onfinish = () => {
        if (this.settlements.get(row)?.animation === animation)
          this.settlements.delete(row);
        if (!this.settlements.size) {
          this.stopWatching?.();
          this.stopWatching = undefined;
        }
      };
    }
    if (this.settlements.size)
      this.stopWatching = observeMotionReduction(() => {
        this.cancel();
      });
  }

  componentWillUnmount() {
    this.cancel();
  }

  render() {
    return this.props.children;
  }
}
