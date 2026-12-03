"use client";

import { useEffect, useState } from "react";

type RevealState = "idle" | { observing: Element } | "revealed";

export function useReveal(): {
  ref: (element: Element | null) => void;
  revealProps: { "data-observing"?: ""; "data-revealed"?: "" };
} {
  const [element, setElement] = useState<Element | null>(null);
  const [state, setState] = useState<RevealState>("idle");
  const revealed = state === "revealed";
  const observing = typeof state === "object" && state.observing === element;

  useEffect(() => {
    if (!element || revealed || typeof IntersectionObserver === "undefined") {
      return;
    }
    const view = element.ownerDocument.defaultView;
    if (!view) return;

    let first = true;
    let active = true;
    let observer: IntersectionObserver | undefined;

    try {
      observer = new IntersectionObserver(
        ([entry], intersectionObserver) => {
          if (!active || !entry) return;

          const { bottom, top, right, left } = entry.boundingClientRect;
          const inViewport =
            bottom > 0 &&
            top < view.innerHeight &&
            right > 0 &&
            left < view.innerWidth;

          if (entry.isIntersecting || (first && inViewport)) {
            setState("revealed");
            intersectionObserver.disconnect();
          } else if (first) {
            setState({ observing: element });
          }
          first = false;
        },
        { threshold: 0 },
      );
      observer.observe(element);
    } catch {
      active = false;
      observer?.disconnect();
      return;
    }

    return () => {
      active = false;
      observer.disconnect();
    };
  }, [element, revealed]);

  return {
    ref: setElement,
    revealProps: {
      ...(observing && { "data-observing": "" }),
      ...(revealed && { "data-revealed": "" }),
    },
  };
}
