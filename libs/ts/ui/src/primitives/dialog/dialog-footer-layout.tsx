"use client";

import { useCallback } from "react";
import styles from "./dialog.module.css";

function observeFooter(
  footer: HTMLElement,
  onStackChange: (stacked: boolean) => void,
) {
  function measure() {
    // The stacked layout still needs the combined unwrapped width of its actions.
    footer.setAttribute("data-measuring", "");
    const stacked = footer.scrollWidth > footer.clientWidth;
    footer.removeAttribute("data-measuring");
    footer.toggleAttribute("data-stacked", stacked);
    onStackChange(getComputedStyle(footer).flexDirection === "column");
  }

  let frame = 0;
  function scheduleMeasurement() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(measure);
  }

  const sizes = new ResizeObserver(scheduleMeasurement);
  sizes.observe(footer);

  const content = new MutationObserver(scheduleMeasurement);
  content.observe(footer, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: ["class", "style", "hidden"],
  });

  const fonts = footer.ownerDocument.fonts;
  fonts.addEventListener("loadingdone", scheduleMeasurement);
  measure();

  return () => {
    cancelAnimationFrame(frame);
    sizes.disconnect();
    content.disconnect();
    fonts.removeEventListener("loadingdone", scheduleMeasurement);
  };
}

function observePreviousFooter(
  marker: HTMLSpanElement | null,
  onStackChange: (stacked: boolean) => void,
) {
  const container = marker?.parentElement;
  const footerClass = styles.footer;
  if (!marker || !container || !footerClass) return;

  const selector = `.${footerClass}`;
  let current: Element | null = null;
  let disconnect: (() => void) | undefined;
  const connect = () => {
    const sibling = marker.previousElementSibling;
    const footer = sibling?.matches(selector)
      ? sibling
      : (sibling?.querySelector(selector) ?? null);
    if (footer === current) return;

    disconnect?.();
    current = footer;
    disconnect =
      footer instanceof HTMLElement
        ? observeFooter(footer, onStackChange)
        : undefined;
  };

  const replacement = new MutationObserver(connect);
  replacement.observe(container, { childList: true, subtree: true });
  connect();

  return () => {
    replacement.disconnect();
    disconnect?.();
  };
}

export function DialogFooterLayout({
  onStackChange,
}: {
  onStackChange: (stacked: boolean) => void;
}) {
  const observe = useCallback(
    (marker: HTMLSpanElement | null) =>
      observePreviousFooter(marker, onStackChange),
    [onStackChange],
  );
  return <span data-slot="dialog-footer-layout" hidden ref={observe} />;
}
