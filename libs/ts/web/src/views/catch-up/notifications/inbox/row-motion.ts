import {
  motionDuration,
  motionReduced,
  observeMotionReduction,
} from "../../../../shell/list-motion";
import { Component, type ReactNode, type RefObject } from "react";
import type { InboxViewProps } from "./inbox-model";

function visibleRowPositions(list: HTMLElement) {
  const positions = new Map<HTMLElement, number>();
  if (motionReduced()) return positions;
  const top = list.getBoundingClientRect().top;
  const pieces = list.querySelectorAll<HTMLElement>(
    "[data-queue-entry]:not([data-also] *, [data-resolved] *), [data-queue-heading], [data-also], [data-resolved]",
  );
  for (const row of pieces) {
    const box = row.getBoundingClientRect();
    if (box.height && box.bottom > 0 && box.top < innerHeight) {
      positions.set(row, box.top - top);
    }
  }
  return positions;
}

type ReceiptGapMotionProps = Pick<
  InboxViewProps,
  "filters" | "order" | "outcomes" | "phone" | "recentOutcomes"
> & {
  cues: ReadonlySet<string>;
  list: RefObject<HTMLDivElement | null>;
  children: ReactNode;
};

export class ReceiptGapMotion extends Component<ReceiptGapMotionProps> {
  private animations = new Map<HTMLElement, Animation>();
  private stopWatching?: () => void;

  private cancel() {
    this.stopWatching?.();
    this.stopWatching = undefined;
    for (const animation of this.animations.values()) animation.cancel();
    this.animations.clear();
  }

  getSnapshotBeforeUpdate(previous: ReceiptGapMotionProps) {
    const { cues, filters, list, order, outcomes, phone, recentOutcomes } =
      this.props;
    if (phone || previous.filters !== filters || previous.order !== order)
      return "reset";
    if (
      list.current &&
      [...cues].some(
        (id) =>
          previous.recentOutcomes.has(id) &&
          !recentOutcomes.has(id) &&
          outcomes[id],
      )
    ) {
      return visibleRowPositions(list.current);
    }
    return null;
  }

  componentDidUpdate(
    _previous: ReceiptGapMotionProps,
    _state: unknown,
    before: Map<HTMLElement, number> | "reset" | null,
  ) {
    if (!before) return;
    this.cancel();
    const list = this.props.list.current;
    if (before === "reset" || !list || !before.size || motionReduced()) return;

    const top = list.getBoundingClientRect().top;
    const shifted = [...before].flatMap(([row, previous]) => {
      if (!list.contains(row)) return [];
      const offset = previous - (row.getBoundingClientRect().top - top);
      return Math.abs(offset) >= 1 ? [{ row, offset }] : [];
    });
    const style = getComputedStyle(list);
    const duration = motionDuration(style, "--duration-base");
    const easing = style.getPropertyValue("--easing-out").trim();
    for (const { row, offset } of shifted) {
      const animation = row.animate(
        [
          { transform: `translateY(${String(offset)}px)` },
          { transform: "none" },
        ],
        { duration, easing },
      );
      this.animations.set(row, animation);
      animation.onfinish = () => {
        if (this.animations.get(row) === animation) this.animations.delete(row);
        if (!this.animations.size) {
          this.stopWatching?.();
          this.stopWatching = undefined;
        }
      };
    }
    if (this.animations.size)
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
