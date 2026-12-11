"use client";

import { useLayoutEffect, useRef, type RefObject } from "react";

type Snapshot = {
  direction: -1 | 1;
  tracks: Map<string, { start: number; spine: boolean }>;
};

function tracks(container: HTMLElement) {
  return Array.from(
    container.querySelectorAll<HTMLElement>("[data-trail-track]"),
  );
}

function isRtl(container: HTMLElement) {
  return getComputedStyle(container).direction === "rtl";
}

function startEdge(track: HTMLElement, rtl: boolean) {
  const { left, right } = track.getBoundingClientRect();
  return rtl ? right : left;
}

export function useTrailMotion(
  ref: RefObject<HTMLDivElement | null>,
  location: string,
) {
  const snapshot = useRef<Snapshot | undefined>(undefined);
  const playing = useRef(new Set<Animation>());

  function prepare(direction: -1 | 1, keyboard: boolean) {
    const container = ref.current;
    snapshot.current =
      container &&
      !keyboard &&
      !matchMedia("(prefers-reduced-motion: reduce)").matches &&
      document.documentElement.dataset.motion !== "reduce"
        ? {
            direction,
            tracks: new Map(
              tracks(container).map((track) => [
                track.getAttribute("data-trail-track") ?? "",
                {
                  start: startEdge(track, isRtl(container)),
                  spine: track.hasAttribute("data-spine"),
                },
              ]),
            ),
          }
        : undefined;
    for (const animation of playing.current) animation.cancel();
    playing.current.clear();
  }

  useLayoutEffect(() => {
    const container = ref.current;
    const before = snapshot.current;
    snapshot.current = undefined;
    if (!container || !before) return;
    const rtl = isRtl(container);
    for (const track of tracks(container)) {
      const key = track.getAttribute("data-trail-track") ?? "";
      const prior = before.tracks.get(key);
      const shift = prior
        ? prior.start - startEdge(track, rtl)
        : before.direction * (rtl ? -28 : 28);
      const spine = track.hasAttribute("data-spine");
      const folding = !!prior && spine && !prior.spine;
      const unfolding = !!prior?.spine && !spine;
      if (Math.abs(shift) < 1 && !folding && !unfolding) continue;
      const animation = track.animate(
        [
          {
            transform: `translateX(${String(shift)}px) scaleX(${folding ? "1.65" : "1"})`,
            clipPath: unfolding
              ? rtl
                ? "inset(0 0 0 72%)"
                : "inset(0 72% 0 0)"
              : "inset(0)",
            opacity: prior ? 1 : 0.72,
          },
          { transform: "none", clipPath: "inset(0)", opacity: 1 },
        ],
        { duration: 170, easing: "cubic-bezier(0.23, 1, 0.32, 1)" },
      );
      playing.current.add(animation);
      animation.onfinish = () => playing.current.delete(animation);
    }
  }, [location, ref]);

  useLayoutEffect(
    () => () => {
      for (const animation of playing.current) animation.cancel();
    },
    [],
  );

  return prepare;
}
