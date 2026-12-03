"use client";

import { useLayoutEffect, useRef, type RefObject } from "react";

type Snapshot = {
  direction: -1 | 1;
  tracks: Map<string, { left: number; spine: boolean }>;
};

function tracks(container: HTMLElement) {
  return Array.from(
    container.querySelectorAll<HTMLElement>("[data-trail-track]"),
  );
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
                  left: track.getBoundingClientRect().left,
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
    for (const track of tracks(container)) {
      const key = track.getAttribute("data-trail-track") ?? "";
      const prior = before.tracks.get(key);
      const left = prior
        ? prior.left - track.getBoundingClientRect().left
        : before.direction * 28;
      const spine = track.hasAttribute("data-spine");
      const folding = !!prior && spine && !prior.spine;
      const unfolding = !!prior?.spine && !spine;
      if (Math.abs(left) < 1 && !folding && !unfolding) continue;
      const animation = track.animate(
        [
          {
            transform: `translateX(${String(left)}px) scaleX(${folding ? "1.65" : "1"})`,
            clipPath: unfolding ? "inset(0 72% 0 0)" : "inset(0)",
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
