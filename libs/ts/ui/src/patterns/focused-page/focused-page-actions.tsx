"use client";

import {
  Fragment,
  type ReactNode,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import styles from "./focused-page.module.css";

type FocusedPageActionsProps = {
  layout: "row" | "stack";
  primary?: ReactNode;
  secondary?: ReactNode;
};

export function FocusedPageActions({
  layout,
  primary,
  secondary,
}: FocusedPageActionsProps) {
  const actions = useRef<HTMLDivElement>(null);
  const focusedAction = useRef<HTMLElement | SVGElement | null>(null);
  const [stacked, setStacked] = useState(layout === "stack");

  useLayoutEffect(() => {
    const focused = focusedAction.current;
    focusedAction.current = null;
    const container = actions.current;
    const document = container?.ownerDocument;
    if (
      focused &&
      document?.activeElement === document?.body &&
      container?.contains(focused)
    ) {
      focused.focus({ preventScroll: true });
    }
  }, [stacked]);

  useLayoutEffect(() => {
    const container = actions.current;
    const sizingContainer = container?.closest(`.${styles.layout ?? ""}`);
    if (!container || !sizingContainer) return;

    const measure = () => {
      const isCompact =
        getComputedStyle(container)
          .getPropertyValue("--focused-page-compact")
          .trim() === "1";
      const nextStacked = layout === "stack" || isCompact;
      if (nextStacked === stacked) return;

      const active = container.ownerDocument.activeElement;
      if (
        (active instanceof HTMLElement || active instanceof SVGElement) &&
        container.contains(active)
      ) {
        focusedAction.current = active;
      }
      setStacked(nextStacked);
    };

    measure();
    // The tray can keep the same width on opposite sides of the page breakpoint.
    const observer = new ResizeObserver(measure);
    observer.observe(sizingContainer);
    return () => {
      observer.disconnect();
    };
  }, [layout, stacked]);

  const slots = [
    <Fragment key="secondary">{secondary}</Fragment>,
    <Fragment key="primary">{primary}</Fragment>,
  ];

  return (
    <div
      ref={actions}
      className={styles.actions}
      data-slot="focused-page-actions"
      data-layout={stacked ? "stack" : "row"}
    >
      {stacked ? slots.reverse() : slots}
    </div>
  );
}
