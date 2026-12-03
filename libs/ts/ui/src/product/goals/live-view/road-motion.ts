import { useEffect, useRef, type RefObject } from "react";

export type StoryMotion = "catch-up" | "achieved";
export type RoadMotion = { event: StoryMotion; occurrence: string | number };

const fade = [{ opacity: 0 }, { opacity: 1 }];

export function useStoryMotion(
  element: RefObject<HTMLElement | null>,
  playback: RoadMotion | undefined,
  preview: (event: StoryMotion | undefined) => void,
) {
  const last = useRef<RoadMotion>(undefined);
  const event = playback?.event;
  const occurrence = playback?.occurrence;
  useEffect(() => {
    if (
      !event ||
      occurrence === undefined ||
      (last.current?.occurrence === occurrence && last.current.event === event)
    )
      return;
    const stage = element.current;
    if (!stage || document.hidden) return;
    const bounds = stage.getBoundingClientRect();
    if (!bounds.width || bounds.bottom <= 0 || bounds.top >= innerHeight)
      return;
    const easing =
      getComputedStyle(stage).getPropertyValue("--easing-out").trim() ||
      "ease-out";
    last.current = { event, occurrence };
    const query = matchMedia("(prefers-reduced-motion: reduce)");
    const prefersReduced = () =>
      query.matches || document.documentElement.dataset.motion === "reduce";
    let running: Animation[] = [];
    let playedReduced = false;
    const clearEffects = () => {
      running.forEach((animation) => {
        animation.cancel();
      });
      running = [];
    };
    const play = (detail: StoryMotion) => {
      const reduced = prefersReduced();
      playedReduced = reduced;
      const animate = (
        nodes: Iterable<Element>,
        frames: Keyframe[],
        duration: number,
        delay = 0,
      ) => {
        for (const node of nodes) {
          if (!node.getBoundingClientRect().width) continue;
          running.push(
            node.animate(reduced ? fade : frames, {
              duration: reduced ? Math.min(duration, 120) : duration,
              delay: reduced ? 0 : delay,
              easing,
              fill: "backwards",
            }),
          );
        }
      };
      if (detail === "achieved") {
        animate(
          stage.querySelectorAll("[data-story-flag]"),
          [{ transform: "translateY(12px)" }, { transform: "translateY(0)" }],
          300,
        );
        return;
      }
      const mask = stage.querySelector("[data-road-reveal]");
      const distance = Number(mask?.getAttribute("data-road-distance"));
      if (mask && distance && !reduced) {
        running.push(
          mask.animate(
            [
              { transform: `translateX(${String(-distance)}px)` },
              { transform: "translateX(0)" },
            ],
            { duration: 300, easing: "linear", fill: "backwards" },
          ),
        );
      } else if (reduced) {
        animate(stage.querySelectorAll("[data-unseen-road]"), fade, 120);
      }
      for (const station of stage.querySelectorAll<HTMLElement>(
        "[data-station-arrival]",
      )) {
        animate(
          station.querySelectorAll(
            "[data-station-picture], [data-station-caption]",
          ),
          fade,
          180,
          Number(station.dataset.stationArrival),
        );
      }
      animate(
        stage.querySelectorAll("[data-story-now]"),
        [
          { opacity: 0, transform: "translateY(8px)" },
          { opacity: 1, transform: "translateY(0)" },
        ],
        180,
        300,
      );
    };
    preview(event);
    let start = requestAnimationFrame(() => {
      start = requestAnimationFrame(() => {
        play(event);
      });
    });
    const end = window.setTimeout(
      () => {
        preview(undefined);
      },
      event === "achieved" ? 900 : 600,
    );
    const cancel = () => {
      cancelAnimationFrame(start);
      clearEffects();
    };
    const reduceMotion = () => {
      if (!playedReduced && prefersReduced()) clearEffects();
    };
    query.addEventListener("change", reduceMotion);
    const preference = new MutationObserver(reduceMotion);
    preference.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-motion"],
    });
    document.addEventListener("visibilitychange", cancel);
    stage.addEventListener("pointerdown", cancel, { once: true });
    stage.addEventListener("keydown", cancel, { once: true });
    return () => {
      clearTimeout(end);
      cancel();
      query.removeEventListener("change", reduceMotion);
      preference.disconnect();
      document.removeEventListener("visibilitychange", cancel);
      stage.removeEventListener("pointerdown", cancel);
      stage.removeEventListener("keydown", cancel);
    };
  }, [element, event, occurrence, preview]);
}
