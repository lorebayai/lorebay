"use client";

import { useCallback, useEffect, useState, type ReactNode } from "react";
import { useOverflowProps } from "./overflow";
import styles from "./visually-hidden.module.css";

const controls =
  'button, a[href], [role="button"], [role="option"], [role^="menuitem"], [role="checkbox"], [role="radio"]';

export function InlineOverflow({
  as: Element,
  className,
  children,
  scrollFromControl = false,
}: {
  as: "dd" | "div" | "dt" | "h1" | "h2" | "h3" | "p" | "span";
  className?: string;
  children: ReactNode;
  scrollFromControl?: boolean;
}) {
  const { ref: measure, ...scrolling } = useOverflowProps("inline");
  const [element, setElement] = useState<HTMLElement | null>(null);
  const ref = useCallback(
    (target: HTMLElement | null) => {
      measure(target);
      if (scrollFromControl) setElement(target);
    },
    [measure, scrollFromControl],
  );
  const control = element?.parentElement?.closest<HTMLElement>(controls);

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
  return (
    <>
      <Element
        className={className}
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
