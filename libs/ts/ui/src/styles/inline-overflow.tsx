"use client";

import {
  Children,
  isValidElement,
  useCallback,
  useEffect,
  useLayoutEffect,
  useState,
  type ReactNode,
} from "react";
import { useOverflowProps } from "./overflow";
import styles from "./visually-hidden.module.css";

const controls =
  'button, a[href], [role="button"], [role="option"], [role^="menuitem"], [role="checkbox"], [role="radio"]';

export function InlineOverflow({
  as: Element,
  className,
  children,
  scrollFromControl = false,
  centerOn,
}: {
  as: "dd" | "div" | "dt" | "h1" | "h2" | "h3" | "p" | "span";
  className?: string;
  children: ReactNode;
  scrollFromControl?: boolean;
  centerOn?: string;
}) {
  const { ref: measure, ...scrolling } = useOverflowProps("inline");
  const [element, setElement] = useState<HTMLElement | null>(null);
  const ref = useCallback(
    (target: HTMLElement | null) => {
      measure(target);
      if (scrollFromControl || centerOn) setElement(target);
    },
    [measure, scrollFromControl, centerOn],
  );
  const control = scrollFromControl
    ? element?.parentElement?.closest<HTMLElement>(controls)
    : undefined;

  useLayoutEffect(() => {
    if (!element || !centerOn) return;
    const frame = element.parentElement;
    const content = element.firstElementChild;
    const anchor = content?.querySelector(centerOn);
    if (!frame || !content || !anchor) return;

    let previousWidth = 0;
    let wasOverflowing = false;
    const updateEdges = () => {
      const max = element.scrollWidth - element.clientWidth;
      const offset = Math.min(max, Math.abs(element.scrollLeft));
      frame.toggleAttribute("data-overflow-start", offset > 0);
      frame.toggleAttribute("data-overflow-end", max - offset > 1);
    };
    const measureCenteredContent = () => {
      const viewport = element.getBoundingClientRect();
      if (!viewport.width || !element.checkVisibility()) return;

      const width = content.getBoundingClientRect().width;
      const overflowing =
        element.scrollWidth > element.clientWidth &&
        getComputedStyle(element).overflowX === "auto";
      if (overflowing && (!wasOverflowing || width !== previousWidth)) {
        const card = anchor.getBoundingClientRect();
        element.scrollBy({
          left:
            card.left + card.width / 2 - (viewport.left + viewport.width / 2),
          behavior: "instant",
        });
      }
      previousWidth = width;
      wasOverflowing = overflowing;
      updateEdges();
    };

    const resize = new ResizeObserver(measureCenteredContent);
    resize.observe(element);
    resize.observe(content);
    element.addEventListener("scroll", updateEdges, { passive: true });
    measureCenteredContent();
    return () => {
      resize.disconnect();
      element.removeEventListener("scroll", updateEdges);
      frame.removeAttribute("data-overflow-start");
      frame.removeAttribute("data-overflow-end");
    };
  }, [centerOn, element]);

  useEffect(() => {
    if (!control || !element || scrolling.tabIndex === undefined) return;
    function move(event: KeyboardEvent) {
      if (
        !element ||
        event.defaultPrevented ||
        event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        event.shiftKey ||
        (event.key !== "ArrowLeft" && event.key !== "ArrowRight")
      )
        return;
      const before = element.scrollLeft;
      element.scrollLeft += event.key === "ArrowLeft" ? -24 : 24;
      if (element.scrollLeft !== before) event.preventDefault();
    }
    control.addEventListener("keydown", move);
    return () => {
      control.removeEventListener("keydown", move);
    };
  }, [control, element, scrolling.tabIndex]);

  const usesControl = !!control && scrolling.tabIndex === 0;
  // Elements may be several pieces in a row, which their own direction would reorder.
  const pieces = Children.toArray(children);
  const [only] = pieces;
  const dir =
    pieces.every((child) => typeof child !== "object") ||
    // One plain element of text is one piece; the scroll start must follow it too.
    (pieces.length === 1 &&
      isValidElement<{ children?: unknown; dir?: string }>(only) &&
      typeof only.type === "string" &&
      only.type !== "bdi" &&
      only.props.dir === undefined &&
      typeof only.props.children === "string")
      ? "auto"
      : undefined;
  return (
    <>
      <Element
        className={className}
        dir={dir}
        {...scrolling}
        ref={ref}
        aria-hidden={usesControl || undefined}
        tabIndex={usesControl ? -1 : scrolling.tabIndex}
      >
        {children}
      </Element>
      {usesControl && <span className={styles.visuallyHidden}>{children}</span>}
    </>
  );
}
