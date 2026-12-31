"use client";

import { useCallback } from "react";
import styles from "./dialog.module.css";

/** The footer's buttons, or null when anything else is drawn beside them. */
function actionsIn(element: Element): Element[] | null {
  const actions: Element[] = [];
  for (const child of element.children) {
    const { display, position } = getComputedStyle(child);
    if (
      display === "none" ||
      position === "absolute" ||
      child.hasAttribute("data-dialog-footer-aside")
    )
      continue;
    if (display === "contents") {
      const nested = actionsIn(child);
      if (!nested) return null;
      actions.push(...nested);
    } else if (child.matches("button, a[href]") && child.textContent.trim()) {
      actions.push(child);
    } else {
      return null;
    }
  }
  return actions;
}

function halvesTooNarrow(footer: HTMLElement, actions: Element[]) {
  const { columnGap, paddingLeft, paddingRight } = getComputedStyle(footer);
  const widest = Math.max(
    ...actions.map((action) => action.getBoundingClientRect().width),
  );
  const aside = footer.querySelector(":scope > [data-dialog-footer-aside]");
  const asideWidth = aside
    ? aside.getBoundingClientRect().width + parseFloat(columnGap)
    : 0;
  const room =
    footer.clientWidth -
    parseFloat(paddingLeft) -
    parseFloat(paddingRight) -
    asideWidth;
  return 2 * widest + parseFloat(columnGap) > room + 0.5;
}

function observeFooter(
  footer: HTMLElement,
  onStackChange: (stacked: boolean, focused: HTMLElement | null) => void,
) {
  // A footer nested deeper belongs to a layout with its own scroll areas.
  const dialog = footer.parentElement?.matches(
    '[role="dialog"], [role="alertdialog"]',
  )
    ? footer.parentElement
    : null;
  const currentHeader = () =>
    Array.from(dialog?.children ?? []).find(
      (child): child is HTMLElement =>
        child instanceof HTMLElement &&
        child.offsetHeight > 0 &&
        getComputedStyle(child).position !== "absolute",
    );
  function markCrowded(hasActions: boolean) {
    const header = currentHeader();
    if (!header || header === footer) return;
    dialog?.toggleAttribute(
      "data-crowded",
      hasActions &&
        header.offsetHeight + footer.offsetHeight > window.innerHeight / 2,
    );
  }

  function measure() {
    const inDialog = footer.closest(
      '[role="dialog"], [role="alertdialog"], [data-ends-as-dialog]',
    );
    const found = inDialog ? actionsIn(footer) : null;
    const actions = found && found.length <= 2 ? found : [];
    // The stacked layout still needs the combined unwrapped width of its actions.
    footer.setAttribute("data-measuring", "");
    const stacked =
      footer.scrollWidth > footer.clientWidth ||
      (actions.length === 2 && halvesTooNarrow(footer, actions));
    footer.removeAttribute("data-measuring");
    footer.toggleAttribute("data-stacked", stacked);
    if (actions.length) {
      footer.setAttribute("data-actions", String(actions.length));
    } else {
      footer.removeAttribute("data-actions");
    }
    const column = getComputedStyle(footer).flexDirection === "column";
    footer.toggleAttribute("data-row", !column);
    const active = footer.ownerDocument.activeElement;
    markCrowded(actions.length > 0);
    onStackChange(
      column,
      active instanceof HTMLElement && footer.contains(active) ? active : null,
    );
  }

  let frame = 0;
  function scheduleMeasurement() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(measure);
  }

  function showFocusedAction() {
    const active = footer.ownerDocument.activeElement;
    if (
      dialog?.hasAttribute("data-crowded") &&
      footer.contains(active) &&
      active?.matches(":focus-visible")
    )
      active.scrollIntoView({ block: "nearest" });
  }

  // A resize can push the keyboard-focused action out of a crowded dialog.
  let settled = 0;
  function handleResize() {
    scheduleMeasurement();
    cancelAnimationFrame(settled);
    // Two frames: the measurement, then any reordering of the actions.
    settled = requestAnimationFrame(() => {
      settled = requestAnimationFrame(showFocusedAction);
    });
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
  window.addEventListener("resize", handleResize);
  measure();

  return () => {
    cancelAnimationFrame(frame);
    cancelAnimationFrame(settled);
    sizes.disconnect();
    content.disconnect();
    fonts.removeEventListener("loadingdone", scheduleMeasurement);
    window.removeEventListener("resize", handleResize);
    dialog?.removeAttribute("data-crowded");
  };
}

function observePreviousFooter(
  marker: HTMLSpanElement | null,
  onStackChange: (stacked: boolean, focused: HTMLElement | null) => void,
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
  onStackChange: (stacked: boolean, focused: HTMLElement | null) => void;
}) {
  const observe = useCallback(
    (marker: HTMLSpanElement | null) =>
      observePreviousFooter(marker, onStackChange),
    [onStackChange],
  );
  return <span data-slot="dialog-footer-layout" hidden ref={observe} />;
}
