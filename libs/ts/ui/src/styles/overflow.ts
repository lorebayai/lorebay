"use client";

import { useEffect, useState } from "react";

export function useOverflowProps(axis: "block" | "inline" | "both" = "block") {
  const [element, setElement] = useState<HTMLElement | null>(null);
  const [overflowing, setOverflowing] = useState(false);

  useEffect(() => {
    if (!element) return;
    const view = element.ownerDocument.defaultView;
    if (!view) return;
    const fonts = element.ownerDocument.fonts;
    let active = true;
    let frame = 0;
    const measure = () => {
      view.cancelAnimationFrame(frame);
      frame = view.requestAnimationFrame(() => {
        const style = view.getComputedStyle(element);
        const inline =
          axis !== "block" &&
          element.scrollWidth > element.clientWidth &&
          ["auto", "scroll"].includes(style.overflowX);
        const block =
          axis !== "inline" && element.scrollHeight > element.clientHeight;
        setOverflowing(inline || block);
      });
    };
    const resize = new ResizeObserver(measure);
    const observe = () => {
      resize.disconnect();
      resize.observe(element);
      for (const child of element.querySelectorAll("*")) resize.observe(child);
      measure();
    };
    const mutation = new MutationObserver(observe);
    mutation.observe(element, {
      childList: true,
      subtree: true,
      characterData: true,
    });
    fonts.addEventListener("loadingdone", measure);
    void fonts.ready.then(() => {
      if (active) measure();
    });
    observe();
    return () => {
      active = false;
      view.cancelAnimationFrame(frame);
      resize.disconnect();
      mutation.disconnect();
      fonts.removeEventListener("loadingdone", measure);
    };
  }, [axis, element]);

  return {
    ref: setElement,
    "data-overflowing": overflowing ? "" : undefined,
    tabIndex: overflowing ? 0 : undefined,
  };
}
