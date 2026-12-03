import { mergeProps } from "@ui-sdk/react/primitive";
import { useMemo, type Ref } from "react";

function shortenDriverMotion(
  content: HTMLElement,
  backdrop: HTMLElement | null,
  finishOpening: boolean,
) {
  const view = content.ownerDocument.defaultView;
  if (!view) return;
  const token = view
    .getComputedStyle(content)
    .getPropertyValue("--select-sheet-fade-size")
    .trim();
  const duration = Number.parseFloat(token) * (token.endsWith("ms") ? 1 : 1000);
  if (!duration) return;

  const contentAnimations = content.getAnimations();
  const openingClock = finishOpening
    ? contentAnimations.find((animation) => {
        const effect = animation.effect;
        return (
          animation.constructor === view.Animation &&
          effect instanceof view.KeyframeEffect &&
          effect.target === content &&
          effect.getKeyframes().some((frame) => "--drawer-progress" in frame)
        );
      })
    : undefined;
  const openingStartTime = openingClock?.startTime;
  const openingDuration = openingClock?.effect?.getTiming().duration;

  const originalDurations = new Set<number>();
  for (const animation of contentAnimations) {
    const effect = animation.effect;
    if (
      animation.constructor !== view.Animation ||
      !(effect instanceof view.KeyframeEffect) ||
      effect.target !== content
    )
      continue;
    const timing = effect.getTiming().duration;
    if (
      typeof timing !== "number" ||
      (finishOpening
        ? timing !== openingDuration || animation.startTime !== openingStartTime
        : timing <= duration)
    )
      continue;
    if (
      !effect
        .getKeyframes()
        .some(
          (frame) =>
            "--drawer-progress" in frame ||
            "--drawer-dim" in frame ||
            "--drawer-expand" in frame ||
            "translate" in frame ||
            (finishOpening && "opacity" in frame),
        )
    )
      continue;
    originalDurations.add(timing);
    if (finishOpening) {
      if (animation.playState !== "finished") animation.finish();
    } else {
      effect.updateTiming({ duration });
    }
  }
  for (const animation of backdrop?.getAnimations() ?? []) {
    const effect = animation.effect;
    if (
      animation.constructor !== view.Animation ||
      !(effect instanceof view.KeyframeEffect) ||
      effect.target !== backdrop
    )
      continue;
    const timing = effect.getTiming().duration;
    if (typeof timing !== "number" || !originalDurations.has(timing)) continue;
    if (effect.getKeyframes().some((frame) => "opacity" in frame)) {
      if (finishOpening) {
        if (
          animation.startTime === openingStartTime &&
          animation.playState !== "finished"
        )
          animation.finish();
      } else {
        effect.updateTiming({ duration });
      }
    }
  }
}

export function createSheetParts(kind: "dialog" | "drawer") {
  let content: HTMLElement | null = null;
  let backdrop: HTMLElement | null = null;
  let restingTranslate = "";
  let opening = false;
  let inputStarted = false;

  function beforeInput() {
    if (!content || !opening) return;
    shortenDriverMotion(content, backdrop, true);
    opening = false;
    inputStarted = true;
  }

  function synchronize() {
    if (!content) return;

    const pointer = kind === "drawer" && content.dataset.driver === "pointer";
    const sheet = kind === "dialog" && content.dataset.presentation === "sheet";
    const fade = content.hasAttribute("data-sheet-fade");
    backdrop?.toggleAttribute("data-sheet-fade", fade && (pointer || sheet));

    const open = content.hasAttribute("data-open");
    if (!pointer || !fade || !open) {
      opening = false;
      inputStarted = false;
    } else if (content.hasAttribute("data-starting-style") && !inputStarted) {
      // Content measurement can replace the SDK opening group during the fade.
      opening = true;
    }
    if (fade && (sheet || pointer))
      shortenDriverMotion(content, backdrop, opening);

    if (!pointer) return;
    if (open) {
      // A partial snap keeps its SDK translation during the exit fade.
      restingTranslate = content.style.translate;
    }
    const translate = fade ? restingTranslate || "none" : "";
    if (
      content.style.getPropertyValue("--sheet-resting-translate") !== translate
    ) {
      content.style.setProperty("--sheet-resting-translate", translate);
    }
  }

  return {
    bindContent: (element: HTMLElement | null) => {
      content = element;
      if (!element) return;
      const observer = new MutationObserver(synchronize);
      observer.observe(element, {
        attributes: true,
        attributeFilter: [
          "data-driver",
          "data-open",
          "data-presentation",
          "data-sheet-fade",
          "data-starting-style",
          "style",
        ],
      });
      if (kind === "drawer") {
        element.addEventListener("pointerdown", beforeInput, true);
        element.addEventListener("keydown", beforeInput, true);
      }
      synchronize();
      return () => {
        element.removeEventListener("pointerdown", beforeInput, true);
        element.removeEventListener("keydown", beforeInput, true);
        observer.disconnect();
        opening = false;
        inputStarted = false;
        content = null;
        backdrop?.removeAttribute("data-sheet-fade");
      };
    },
    bindBackdrop: (element: HTMLElement | null) => {
      backdrop = element;
      synchronize();
      return () => {
        backdrop = null;
      };
    },
  };
}

export type SheetParts = ReturnType<typeof createSheetParts>;

export function useSheetPartRef<T extends HTMLElement>(
  ref: Ref<T> | undefined,
  bind: ((element: HTMLElement | null) => (() => void) | undefined) | undefined,
) {
  return useMemo(
    () => mergeProps({ ref }, { ref: bind }).ref as Ref<T> | undefined,
    [ref, bind],
  );
}
