"use client";

import { useTranslations } from "#translator";
import { useRef, useState, type RefObject } from "react";
import { CanvasStage } from "../../../patterns/canvas";
import type { Camera } from "../../../patterns/canvas/camera-controller";
import type { CanvasStageProps } from "../../../patterns/canvas/canvas-stage";
import css from "./road.module.css";

export function LiveRoadCamera({
  kind,
  camera,
  shortcuts,
  onStationFocus,
  onBrowse,
  ...stage
}: Pick<
  CanvasStageProps,
  "worldRef" | "stageRef" | "className" | "children"
> & {
  kind: "goal" | "task";
  camera: RefObject<Camera | null>;
  shortcuts?: boolean;
  onStationFocus?: (focused: boolean) => void;
  onBrowse?: () => void;
}) {
  const t = useTranslations();
  return (
    <CanvasStage
      {...stage}
      worldClassName={css.world}
      data-stage-camera=""
      role="region"
      aria-label={t(
        kind === "goal"
          ? "ui.goalLive.liveRoad.goalCanvasLabel"
          : "ui.goalLive.liveRoad.taskCanvasLabel",
        { shortcuts: shortcuts === false ? "no" : "yes" },
      )}
      onPointerDownCapture={
        onBrowse
          ? (event) => {
              if (
                event.target instanceof Element &&
                !event.target.closest("button, a")
              )
                onBrowse();
            }
          : undefined
      }
      onWheelCapture={onBrowse}
      onKeyDownCapture={
        onBrowse
          ? (event) => {
              if (event.key === "Home" || event.key.startsWith("Arrow"))
                onBrowse();
            }
          : undefined
      }
      onFocusCapture={(event) => {
        const target = event.target;
        if (
          target instanceof HTMLElement &&
          target !== event.currentTarget &&
          (kind === "task"
            ? target.matches(":focus-visible")
            : !target.closest("[data-detail-sheet]"))
        ) {
          onStationFocus?.(true);
          camera.current?.reveal(
            target.getBoundingClientRect(),
            kind === "task" ? 24 : 5,
          );
        } else onStationFocus?.(false);
      }}
      onBlurCapture={
        onStationFocus
          ? (event) => {
              if (!event.currentTarget.contains(event.relatedTarget))
                onStationFocus(false);
            }
          : undefined
      }
    />
  );
}

export function watchRoadSize(
  elements: readonly Element[],
  measure: () => void,
) {
  const observer = new ResizeObserver(measure);
  for (const element of elements) observer.observe(element);
  window.addEventListener("resize", measure);
  return () => {
    observer.disconnect();
    window.removeEventListener("resize", measure);
  };
}

export function useRoadWindow() {
  const [visible, setVisible] = useState({ left: -250, right: 1500 });
  const measured = useRef(visible);
  function measure(current: Camera) {
    const left = -current.x / current.s - 164;
    const right = left + current.frameBox.w / current.s + 328;
    if (
      Math.abs(measured.current.left - left) >= 60 ||
      Math.abs(measured.current.right - right) >= 60
    ) {
      measured.current = { left, right };
      setVisible(measured.current);
    }
  }
  return { visible, measure };
}

export function usePlacedChapters<T extends { id: string }>(
  latest: readonly T[],
  hold: boolean,
) {
  const [placed, setPlaced] = useState(latest);
  const keepPlaces =
    hold &&
    latest.length > placed.length &&
    placed.every(({ id }, index) => latest[index]?.id === id);
  if (!keepPlaces && placed !== latest) setPlaced(latest);
  return { placed, keepPlaces };
}

function textBounds(target: Element) {
  const range = document.createRange();
  const text = document.createTreeWalker(target, NodeFilter.SHOW_TEXT);
  let left = Infinity;
  let right = -Infinity;
  let top = Infinity;
  let bottom = -Infinity;
  for (let node = text.nextNode(); node; node = text.nextNode()) {
    range.selectNodeContents(node);
    const bounds = range.getBoundingClientRect();
    if (!bounds.width) continue;
    left = Math.min(left, bounds.left);
    right = Math.max(right, bounds.right);
    top = Math.min(top, bounds.top);
    bottom = Math.max(bottom, bounds.bottom);
  }
  return Number.isFinite(left)
    ? new DOMRect(left, top, right - left, bottom - top)
    : target.getBoundingClientRect();
}

function watchTaskStationEdges(camera: HTMLElement) {
  const observer = new IntersectionObserver(
    (entries) => {
      for (const { target, rootBounds, boundingClientRect } of entries) {
        const station = target.parentElement;
        if (!rootBounds || !station) continue;
        const center = (boundingClientRect.left + boundingClientRect.right) / 2;
        const clipped = center < rootBounds.left || center > rootBounds.right;
        station.toggleAttribute("data-camera-clipped", clipped);
        if (clipped && station.contains(document.activeElement))
          camera.focus({ preventScroll: true });
      }
    },
    { root: camera, rootMargin: "0px -21px", threshold: [0, 0.5, 1] },
  );
  for (const mark of camera.querySelectorAll(
    "[data-task-station] [data-station-picture]",
  ))
    observer.observe(mark);
  return () => {
    observer.disconnect();
  };
}

export function watchRoadCaptions(
  stage: HTMLElement,
  panel: boolean,
  taskCamera?: Camera,
) {
  const camera = stage.querySelector<HTMLElement>("[data-stage-camera]");
  if (!camera) return;
  const stopMarks = taskCamera ? watchTaskStationEdges(camera) : undefined;
  const pieces = stage.querySelectorAll<HTMLElement>(
    "[data-next-piece], [data-station-caption], [data-live-caption]",
  );
  const taskScope =
    panel && taskCamera && stage.closest("[data-task-canvas-scope]");
  const panelElement =
    panel &&
    (taskScope
      ? taskScope.querySelector(":scope > [data-canvas-overlay]")
      : stage.parentElement?.querySelector("[data-canvas-overlay]"));
  function apply(
    target: Element,
    piece: DOMRectReadOnly,
    boundary: DOMRectReadOnly,
    overlay?: DOMRectReadOnly,
  ) {
    const next = target.hasAttribute("data-next-piece");
    const needsTextBounds =
      taskCamera &&
      overlay &&
      piece.right + 4 > overlay.left &&
      piece.left - 4 < overlay.right;
    const words = needsTextBounds ? textBounds(target) : piece;
    let cut =
      piece.width > 0 &&
      (piece.left < boundary.left || piece.right > boundary.right);
    let captionWidth: string | undefined;
    if (taskCamera && target instanceof HTMLElement) {
      const center = (piece.left + piece.right) / 2;
      const room = Math.max(
        0,
        2 * Math.min(center - boundary.left - 16, boundary.right - 16 - center),
      );
      captionWidth = `${String(room / taskCamera.s)}px`;
      cut = room < 90;
    }
    const nextWords =
      next &&
      target
        .querySelector(`[data-overview-caption], .${String(css.stationName)}`)
        ?.getBoundingClientRect();
    const overlap =
      overlay &&
      (taskCamera || next) &&
      words.right + 4 > overlay.left &&
      words.left - 4 < overlay.right &&
      Math.max(words.bottom, nextWords ? nextWords.bottom : words.bottom) >
        overlay.top &&
      Math.min(words.top, nextWords ? nextWords.top : words.top) <
        overlay.bottom;
    const covered = Boolean(cut || overlap);
    return () => {
      if (
        captionWidth &&
        target instanceof HTMLElement &&
        target.style.getPropertyValue("--task-visible-caption") !== captionWidth
      )
        target.style.setProperty("--task-visible-caption", captionWidth);
      if (target.hasAttribute("data-covered") !== covered)
        target.toggleAttribute("data-covered", covered);
    };
  }
  if (!panelElement) {
    const observer = new IntersectionObserver(
      (entries) => {
        const writes: (() => void)[] = [];
        for (const { target, rootBounds, boundingClientRect } of entries) {
          if (!rootBounds) continue;
          const boundary = taskCamera
            ? new DOMRect(
                rootBounds.x - 16,
                rootBounds.y,
                rootBounds.width + 32,
                rootBounds.height,
              )
            : rootBounds;
          writes.push(apply(target, boundingClientRect, boundary));
        }
        for (const write of writes) write();
      },
      {
        root: camera,
        rootMargin: taskCamera ? "0px -16px" : "0px 2px",
        threshold: taskCamera ? [0, 0.25, 0.5, 0.75, 1] : [0, 1],
      },
    );
    for (const piece of pieces) observer.observe(piece);
    return () => {
      stopMarks?.();
      observer.disconnect();
    };
  }

  const overlayTarget = () => panelElement.firstElementChild ?? panelElement;
  const hideCovered = () => {
    const overlay = overlayTarget().getBoundingClientRect();
    const bounds = camera.getBoundingClientRect();
    const boundary = taskCamera
      ? bounds
      : new DOMRect(bounds.x - 2, bounds.y, bounds.width + 4, bounds.height);
    const writes = [...pieces].map((piece) =>
      apply(piece, piece.getBoundingClientRect(), boundary, overlay),
    );
    for (const write of writes) write();
  };
  let read = 0;
  const frame = requestAnimationFrame(() => {
    read = window.setTimeout(hideCovered, 0);
  });
  let curtain: IntersectionObserver | undefined;
  const stop = taskCamera
    ? watchRoadSize(
        overlayTarget() !== panelElement
          ? [panelElement, overlayTarget(), camera]
          : [panelElement, camera],
        () => {
          const bounds = camera.getBoundingClientRect();
          const panelLeft = overlayTarget().getBoundingClientRect().left;
          const inset = Math.max(0, bounds.right - panelLeft + 4);
          curtain?.disconnect();
          curtain = new IntersectionObserver(hideCovered, {
            root: camera,
            rootMargin: `0px -${String(inset)}px 0px 0px`,
            threshold: [0, 0.25, 0.5, 0.75, 1],
          });
          for (const piece of pieces) curtain.observe(piece);
          hideCovered();
        },
      )
    : undefined;
  return () => {
    stop?.();
    stopMarks?.();
    curtain?.disconnect();
    cancelAnimationFrame(frame);
    window.clearTimeout(read);
  };
}
