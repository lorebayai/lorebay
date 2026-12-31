"use client";

import { bindDrag, bindDragPreview, createAutoScroll } from "@ui-sdk/core";
import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type PointerEvent,
} from "react";
import css from "./review-drag.module.css";

export type ReviewMove = "accept" | "changes";
type ReviewTarget = "done" | "agents";

export type DragPreview = {
  taskKey: string;
  target: ReviewTarget;
};

type DragOptions = {
  enabled: boolean;
  preview?: DragPreview;
  feedbackContext?: string;
  canMove?: (id: string, move: ReviewMove) => boolean;
  onDecision: (
    taskKey: string,
    move: ReviewMove,
    trigger?: HTMLButtonElement,
  ) => void;
};

type Point = { x: number; y: number };
type PointerPosition = Point & { time: number };
type DragCopy = ReturnType<typeof bindDragPreview>;
type Lift = { taskKey: string; target?: ReviewTarget };
type BlockedPull = { taskKey: string; message: string };

const mouseMedia = "(hover: hover) and (pointer: fine)";
const pullThreshold = 6;
const moves: Record<ReviewTarget, ReviewMove> = {
  done: "accept",
  agents: "changes",
};

function targetAt(scroller: HTMLElement, { x, y }: Point) {
  const lane = scroller.ownerDocument
    .elementFromPoint(x, y)
    ?.closest<HTMLElement>("[data-kanban-drop]");
  const target = lane?.dataset.kanbanDrop;
  if (
    lane &&
    scroller.contains(lane) &&
    (target === "done" || target === "agents")
  ) {
    return target;
  }
}

function reveal(scroller: HTMLElement, element: HTMLElement, gutter = 8) {
  const viewport = scroller.getBoundingClientRect();
  const box = element.getBoundingClientRect();
  const offset =
    box.left < viewport.left
      ? box.left - viewport.left - gutter
      : Math.max(0, box.right - viewport.right + gutter);
  if (offset) scroller.scrollBy({ left: offset, behavior: "instant" });
}

function revealPreviewTargets(scroller: HTMLElement, target: HTMLElement) {
  const first = scroller.querySelector('[data-kanban-drop="agents"]');
  const last = scroller.querySelector<HTMLElement>('[data-kanban-drop="done"]');
  if (first && last) {
    const from = first.getBoundingClientRect();
    const to = last.getBoundingClientRect();
    const span = Math.max(from.right, to.right) - Math.min(from.left, to.left);
    if (span <= scroller.clientWidth) {
      reveal(scroller, last, Math.min(8, scroller.clientWidth - span));
      return;
    }
  }
  reveal(scroller, target);
}

function makeCopy(source: HTMLElement, from: Point) {
  // The preview captures the source's appearance before hiding it in the lane.
  const origin = source.getAttribute("data-kanban-drag-origin");
  source.removeAttribute("data-kanban-drag-origin");
  const copy = bindDragPreview(source, from);
  if (origin !== null) source.setAttribute("data-kanban-drag-origin", origin);
  copy.el.dataset.kanbanDragCopy = "";
  if (css.copy) copy.el.classList.add(css.copy);
  copy.el.style.removeProperty("border-radius");
  return copy;
}

function positionOf(event: globalThis.PointerEvent): PointerPosition {
  return { x: event.clientX, y: event.clientY, time: event.timeStamp };
}

function remember(samples: PointerPosition[], position: PointerPosition) {
  samples.push(position);
  while ((samples[0]?.time ?? position.time) < position.time - 90) {
    samples.shift();
  }
}

function velocityOf(samples: PointerPosition[], at: PointerPosition): Point {
  const from = samples.find((sample) => at.time - sample.time >= 8);
  if (!from || at.time - from.time > 90) return { x: 0, y: 0 };
  const scale = 1000 / (at.time - from.time);
  return { x: (at.x - from.x) * scale, y: (at.y - from.y) * scale };
}

function spring(from: number, velocity: number, seconds: number) {
  const frequency = 25;
  const damping = 0.82 * frequency;
  const oscillation = Math.sqrt(frequency ** 2 - damping ** 2);
  return (
    Math.exp(-damping * seconds) *
    (from * Math.cos(oscillation * seconds) +
      ((velocity + damping * from) / oscillation) *
        Math.sin(oscillation * seconds))
  );
}

function springBack(
  copy: DragCopy,
  from: Point,
  to: Point,
  velocity: Point,
  onFinish: () => void,
) {
  const start = performance.now();
  let frame = 0;
  const stop = () => {
    cancelAnimationFrame(frame);
    copy.remove();
    onFinish();
  };
  const tick = (now: number) => {
    const seconds = Math.max(0, (now - start) / 1000);
    const x = spring(from.x - to.x, velocity.x, seconds);
    const y = spring(from.y - to.y, velocity.y, seconds);
    copy.move(to.x + x, to.y + y);
    if (seconds >= 0.42 || (seconds > 0.18 && Math.hypot(x, y) < 0.7)) {
      stop();
    } else {
      frame = requestAnimationFrame(tick);
    }
  };
  frame = requestAnimationFrame(tick);
  return stop;
}

export function useReviewDrag({
  enabled,
  preview,
  feedbackContext,
  canMove,
  onDecision,
}: DragOptions) {
  const scrollerRef = useRef<HTMLElement | null>(null);
  const stopTracking = useRef<(() => void) | null>(null);
  const stopReturn = useRef<(() => void) | null>(null);
  const decide = useRef(onDecision);
  const allows = useRef(canMove);
  const bindScroller = useCallback((node: HTMLElement | null) => {
    scrollerRef.current = node;
  }, []);
  const [lift, setLift] = useState<Lift | null>(null);
  const [blocked, setBlocked] = useState<BlockedPull>();
  const [returning, setReturning] = useState<string>();
  const [dismissedPreview, setDismissedPreview] = useState<string>();
  const previewId = preview && `${preview.taskKey}/${preview.target}`;
  const showingPreview = enabled && preview && dismissedPreview !== previewId;
  const demoTask = showingPreview ? preview.taskKey : undefined;
  const demoTarget = showingPreview ? preview.target : undefined;
  const current = enabled
    ? (lift ?? (demoTask && { taskKey: demoTask, target: demoTarget }))
    : null;
  const taskKey = current ? current.taskKey : undefined;
  const over = current ? current.target : undefined;

  useLayoutEffect(() => {
    decide.current = onDecision;
    allows.current = canMove;
  }, [canMove, onDecision]);

  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => {
      if (!enabled) {
        setLift(null);
        setReturning(undefined);
      }
      setBlocked(undefined);
      if (!previewId) setDismissedPreview(undefined);
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [enabled, feedbackContext, previewId]);

  useLayoutEffect(() => {
    return () => {
      stopTracking.current?.();
      stopReturn.current?.();
    };
  }, [enabled]);

  useLayoutEffect(() => {
    if (!demoTask || !demoTarget) return;
    const scroller = scrollerRef.current;
    const source = scroller?.querySelector<HTMLElement>(
      `[data-kanban-drag-key="${CSS.escape(demoTask)}"][data-kanban-draggable]`,
    );
    const target = scroller?.querySelector<HTMLElement>(
      `[data-kanban-drop="${demoTarget}"]`,
    );
    if (!scroller || !source || !target) return;
    revealPreviewTargets(scroller, target);
    const card = source.getBoundingClientRect();
    const grip = Math.min(32, card.height / 2);
    const copy = makeCopy(source, {
      x: card.left + card.width / 2,
      y: card.top + grip,
    });
    const positionCopy = () => {
      const lane = target.getBoundingClientRect();
      copy.move(
        lane.left + lane.width / 2,
        lane.top + Math.min(116, lane.height / 3) + grip,
      );
    };
    positionCopy();
    const observer = new ResizeObserver(() => {
      revealPreviewTargets(scroller, target);
      positionCopy();
    });
    observer.observe(scroller);
    observer.observe(target);
    scroller.addEventListener("scroll", positionCopy, { passive: true });
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.isComposing) return;
      event.preventDefault();
      event.stopPropagation();
      setDismissedPreview(previewId);
    };
    scroller.ownerDocument.addEventListener("keydown", onEscape, true);
    return () => {
      copy.remove();
      observer.disconnect();
      scroller.removeEventListener("scroll", positionCopy);
      scroller.ownerDocument.removeEventListener("keydown", onEscape, true);
    };
  }, [demoTask, demoTarget, previewId]);

  function begin(
    event: PointerEvent<HTMLElement>,
    key: string,
    blockedMessage?: string,
  ) {
    const down = event.nativeEvent;
    if (
      event.defaultPrevented ||
      down.button !== 0 ||
      down.pointerType === "touch" ||
      !matchMedia(mouseMedia).matches ||
      (event.target instanceof Element &&
        event.target.closest("[data-drag-ignore]"))
    ) {
      return;
    }

    const source = event.currentTarget;
    const scroller = scrollerRef.current;
    if (!scroller?.getClientRects().length || stopTracking.current) return;

    if (blockedMessage) {
      const unbind = bindDrag(source, down, {
        threshold: pullThreshold,
        onStart: () => {
          setDismissedPreview(previewId);
          setBlocked((previous) =>
            previous?.taskKey === key && previous.message === blockedMessage
              ? previous
              : { taskKey: key, message: blockedMessage },
          );
        },
        onMove: () => {},
        onEnd: () => {
          stopTracking.current = null;
        },
      });
      stopTracking.current = () => {
        unbind();
        stopTracking.current = null;
      };
      return;
    }

    const trigger = source.querySelector<HTMLButtonElement>(
      "button[data-kanban-card-open]",
    );
    const origin = source.getBoundingClientRect();
    const from = positionOf(down);
    const samples = [from];
    let last = from;
    let target: ReviewTarget | undefined;
    let copy: DragCopy | undefined;

    const updateTarget = () => {
      if (!copy) return;
      const candidate = targetAt(scroller, last);
      const next =
        candidate && (allows.current?.(key, moves[candidate]) ?? true)
          ? candidate
          : undefined;
      if (target === next) return;
      target = next;
      setLift({ taskKey: key, target });
    };
    const autoScroll = createAutoScroll({
      edge: 36,
      speed: 12,
      ignore: () => copy?.el,
      onScroll: updateTarget,
    });
    const unbind = bindDrag(source, down, {
      threshold: pullThreshold,
      cancelOnEscape: true,
      onStart: () => {
        stopReturn.current?.();
        setBlocked(undefined);
        setDismissedPreview(previewId);
        trigger?.focus({ preventScroll: true });
        copy = makeCopy(source, from);
        setLift({ taskKey: key });
      },
      onMove: ({ x, y, event: move }) => {
        if (!copy) return;
        last = { x, y, time: move.timeStamp };
        remember(samples, last);
        copy.move(x, y);
        autoScroll.update(x, y);
        updateTarget();
      },
      onEnd: (end, canceled) => {
        stopTracking.current = null;
        autoScroll.stop();
        if (!copy) return;
        if (!scroller.getClientRects().length) {
          copy.remove();
          setLift(null);
          return;
        }
        const at = canceled ? last : positionOf(end);
        const candidate = !canceled && targetAt(scroller, at);
        const landed =
          candidate && (allows.current?.(key, moves[candidate]) ?? true)
            ? candidate
            : undefined;
        setLift(null);
        if (
          landed &&
          source.isConnected &&
          source.hasAttribute("data-kanban-draggable")
        ) {
          copy.remove();
          decide.current(key, moves[landed], trigger ?? undefined);
          return;
        }
        if (scroller.isConnected && source.isConnected)
          reveal(scroller, source);
        trigger?.focus({ preventScroll: true });
        if (
          !source.isConnected ||
          source.ownerDocument.documentElement.dataset.motion === "reduce" ||
          matchMedia("(prefers-reduced-motion: reduce)").matches
        ) {
          copy.remove();
          return;
        }
        const box = source.getBoundingClientRect();
        const to = {
          x: from.x + box.left - origin.left,
          y: from.y + box.top - origin.top,
        };
        const velocity = velocityOf(samples, {
          ...at,
          time: canceled ? performance.now() : at.time,
        });
        setReturning(key);
        copy.move(at.x, at.y);
        stopReturn.current = springBack(copy, at, to, velocity, () => {
          stopReturn.current = null;
          setReturning(undefined);
        });
      },
    });
    stopTracking.current = () => {
      unbind();
      autoScroll.stop();
      copy?.remove();
      stopTracking.current = null;
    };
  }

  return {
    active: taskKey !== undefined,
    blocked: enabled ? blocked : undefined,
    taskKey,
    over,
    canTarget: (target: ReviewTarget) =>
      taskKey !== undefined && (canMove?.(taskKey, moves[target]) ?? true),
    scrollProps: {
      "data-kanban-scroll": "",
      "data-kanban-lift": taskKey !== undefined || !!returning || undefined,
      ref: bindScroller,
    },
    cardProps(key: string, canDrag: boolean, blockedMessage?: string) {
      const draggable = enabled && canDrag;
      return {
        "data-kanban-drag-key": key,
        "data-kanban-draggable": draggable || undefined,
        "data-kanban-drag-origin":
          enabled && (taskKey === key || returning === key) ? "" : undefined,
        onPointerDown:
          enabled && (canDrag || blockedMessage)
            ? (event: PointerEvent<HTMLElement>) => {
                begin(event, key, canDrag ? undefined : blockedMessage);
              }
            : undefined,
      };
    },
    laneProps(target?: ReviewTarget) {
      return {
        "data-kanban-drop": target,
        "data-kanban-drag-lane":
          taskKey === undefined
            ? undefined
            : target === undefined ||
                canMove?.(taskKey, moves[target]) === false
              ? "muted"
              : target === over
                ? "over"
                : "ready",
      };
    },
  };
}
