"use client";

import { useLayoutEffect, useState } from "react";
import { observeBlockScrollEdges } from "../../styles/scroll-edges";
import styles from "./scroll-fade.module.css";

export const scrollFadeClass = styles.fade;

/** Returns a callback ref that tracks vertical scroll-edge fade attributes while enabled. */
export function useBlockScrollFade(enabled = true) {
  const [element, setElement] = useState<HTMLElement | null>(null);

  useLayoutEffect(() => {
    if (!element) return;
    if (!enabled) {
      element.removeAttribute("data-fade-before");
      element.removeAttribute("data-fade-after");
      return;
    }
    const stop = observeBlockScrollEdges(element);
    return () => {
      stop();
      element.removeAttribute("data-fade-before");
      element.removeAttribute("data-fade-after");
    };
  }, [element, enabled]);

  return setElement;
}
