"use client";

import { useTranslations } from "#translator";
import { ArrowDown } from "lucide-react";
import {
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
} from "react";
import { Button, type ButtonProps } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
import css from "./read-first.module.css";

const DEFAULT_PRESS_DELAY_MS = 600;
const SCROLL_STEP_RATIO = 0.7;
const MIN_SCROLL_STEP_PX = 48;
const VISIBLE_OPACITY_FLOOR = 0.99;
const RAPID_SCROLL_WINDOW_MS = 500;
// FullScreenView keeps a closed dialog wrapper around the visible inline view.
const HIDDEN_SELECTOR =
  "[inert], [hidden], [aria-hidden='true'], :is([data-starting-style], [data-ending-style], [data-closed]):not([data-inline-view])";

export const ReadFirstPressDelay = createContext(DEFAULT_PRESS_DELAY_MS);

const readState = new Map<string, boolean>();
const mounted = new Map<string, Set<HTMLElement>>();
const listeners = new Set<() => void>();
let lastShowRestAt = 0;
let version = 0;

function emit() {
  version += 1;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function setState(key: string, value: boolean) {
  const previous = readState.get(key);
  if (previous === true || previous === value) return;
  readState.set(key, value);
  emit();
}

export function readFirstKey(
  ...parts: readonly (string | number | boolean | null | undefined)[]
): string {
  return JSON.stringify(parts);
}

export function isTextRead(textKey?: string): boolean {
  return !textKey || readState.get(textKey) === true;
}

export function useReadFirstVersion(): number {
  return useSyncExternalStore(
    subscribe,
    () => version,
    () => 0,
  );
}

export function useTextRead(textKey?: string): boolean | undefined {
  return useSyncExternalStore(
    subscribe,
    () => (textKey ? readState.get(textKey) : true),
    () => (textKey ? undefined : true),
  );
}

export function useShowRestLabel(): string {
  const t = useTranslations();
  return t("ui.shared.readFirst.showRest");
}

export function useReadRestLabel(): string {
  const t = useTranslations();
  return t("ui.shared.readFirst.readRest");
}

function isScrollableY(el: HTMLElement): boolean {
  const overflow = getComputedStyle(el).overflowY;
  return overflow === "auto" || overflow === "scroll" || overflow === "overlay";
}

function isAnimating(el: HTMLElement): boolean {
  const doc = el.ownerDocument;
  if (typeof doc.getAnimations !== "function") return false;
  return doc.getAnimations().some((anim) => {
    if (anim.playState !== "running") return false;
    const effect = anim.effect;
    return (
      effect instanceof KeyframeEffect &&
      effect.target !== null &&
      (effect.target === el || effect.target.contains(el))
    );
  });
}

function visibilityState(el: HTMLElement): "visible" | "clipped" | "hidden" {
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return "hidden";
  let clipped = false;
  let hidden = el.closest(HIDDEN_SELECTOR) !== null;
  // A fixed sheet escapes outer overflow; the hit test still catches a real cover.
  let fixed = false;
  let node: HTMLElement | null = el;
  while (node && node !== el.ownerDocument.body) {
    const style = getComputedStyle(node);
    if (
      style.display === "none" ||
      style.visibility === "hidden" ||
      style.visibility === "collapse" ||
      Number(style.opacity) < VISIBLE_OPACITY_FLOOR
    )
      hidden = true;
    if (
      !fixed &&
      node !== el &&
      style.display !== "contents" &&
      style.overflowY !== "visible"
    ) {
      const box = node.getBoundingClientRect();
      if (rect.bottom <= box.top + 1 || rect.top >= box.bottom - 1)
        clipped = true;
    }
    fixed ||= style.position === "fixed";
    node = node.parentElement;
  }
  return clipped ? "clipped" : hidden ? "hidden" : "visible";
}

/** Returns true when visibly uncovered, false when unread, undefined while settling. */
function evaluateMarker(el: HTMLElement): boolean | undefined {
  if (!el.isConnected) return false;
  const state = visibilityState(el);
  if (state === "clipped") return false;
  if (isAnimating(el)) return undefined;
  if (state === "hidden") return false;
  const rect = el.getBoundingClientRect();
  const win = el.ownerDocument.defaultView;
  if (!win) return false;
  const x = Math.min(
    Math.max(rect.left + rect.width / 2, 0),
    win.innerWidth - 1,
  );
  const y = rect.top + rect.height / 2;
  if (y < 0 || y >= win.innerHeight) return false;
  const hit = el.ownerDocument.elementFromPoint(x, y);
  return hit !== null && el.contains(hit);
}

function pickMarker(textKey: string): HTMLElement | undefined {
  const nodes = mounted.get(textKey);
  if (!nodes) return undefined;
  for (const el of nodes) {
    if (el.isConnected && !el.closest(HIDDEN_SELECTOR)) return el;
  }
  return undefined;
}

function scrollTargetFor(el: HTMLElement): Element | null {
  const canScroll = (node: Element) =>
    node.scrollHeight > node.clientHeight + 1 &&
    node.scrollTop + node.clientHeight < node.scrollHeight - 1;
  let node = el.parentElement;
  while (node && node !== el.ownerDocument.body) {
    if (isScrollableY(node) && canScroll(node)) return node;
    node = node.parentElement;
  }
  const doc = el.ownerDocument.scrollingElement;
  return doc && canScroll(doc) ? doc : null;
}

export function showRest(textKey: string): boolean {
  const el = pickMarker(textKey);
  if (!el) return false;
  const win = el.ownerDocument.defaultView;
  const reduced =
    (win?.matchMedia("(prefers-reduced-motion: reduce)").matches ?? false) ||
    el.ownerDocument.documentElement.dataset.motion === "reduce";
  const now = performance.now();
  const behavior: ScrollBehavior =
    reduced || now - lastShowRestAt < RAPID_SCROLL_WINDOW_MS
      ? "auto"
      : "smooth";
  lastShowRestAt = now;
  if (el.getBoundingClientRect().top < 0) {
    el.scrollIntoView({ block: "center", behavior });
    return true;
  }
  const scroller = scrollTargetFor(el);
  if (scroller) {
    const step = Math.max(
      MIN_SCROLL_STEP_PX,
      Math.round(scroller.clientHeight * SCROLL_STEP_RATIO),
    );
    scroller.scrollBy({ top: step, behavior });
    return true;
  }
  el.scrollIntoView({ block: "center", behavior });
  if (evaluateMarker(el) === true) el.focus({ preventScroll: true });
  return true;
}

export function TextEnd({
  textKey,
  clipped = false,
}: {
  textKey: string;
  clipped?: boolean;
}) {
  const t = useTranslations();
  const ref = useRef<HTMLDivElement>(null);
  const state = useTextRead(textKey);
  const read = state === true;

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    let set = mounted.get(textKey);
    if (!set) {
      set = new Set();
      mounted.set(textKey, set);
    }
    set.add(el);
    if (read) {
      return () => {
        set.delete(el);
        if (set.size === 0) mounted.delete(textKey);
      };
    }

    let frame = 0;
    let intersecting = false;
    let stopped = false;

    const check = (schedule: boolean) => {
      if (stopped || isTextRead(textKey)) return;
      const result = evaluateMarker(el);
      if (result === true) {
        setState(textKey, true);
        stopped = true;
        return;
      }
      if (result === false) setState(textKey, false);
      if (schedule && (intersecting || result === undefined)) {
        frame = requestAnimationFrame(() => {
          check(true);
        });
      }
    };

    const restart = () => {
      if (frame) {
        cancelAnimationFrame(frame);
        frame = 0;
      }
      check(true);
    };

    check(true);
    const observer =
      typeof IntersectionObserver === "function"
        ? new IntersectionObserver((entries) => {
            intersecting = entries.some((entry) => entry.isIntersecting);
            restart();
          })
        : null;
    observer?.observe(el);
    const doc = el.ownerDocument;
    doc.addEventListener("scroll", restart, { capture: true, passive: true });
    doc.defaultView?.addEventListener("resize", restart, { passive: true });
    return () => {
      stopped = true;
      if (frame) cancelAnimationFrame(frame);
      observer?.disconnect();
      doc.removeEventListener("scroll", restart, true);
      doc.defaultView?.removeEventListener("resize", restart);
      set.delete(el);
      if (set.size === 0) mounted.delete(textKey);
    };
  }, [read, textKey]);

  return (
    <div
      ref={ref}
      className={css.end}
      role="note"
      tabIndex={read || clipped ? -1 : 0}
      data-text-end=""
      data-read-state={
        state === true ? "read" : state === false ? "unread" : "pending"
      }
      onFocus={() => {
        const el = ref.current;
        if (!el || clipped) return;
        const hit = evaluateMarker(el);
        if (hit === true) {
          setState(textKey, true);
          return;
        }
        if (visibilityState(el) === "visible") {
          el.scrollIntoView({ block: "center", behavior: "instant" });
          if (evaluateMarker(el) === true) setState(textKey, true);
        }
      }}
    >
      <span className={css.label}>{t("ui.shared.readFirst.endOfText")}</span>
    </div>
  );
}

export type ReadFirstButtonProps = ButtonProps & {
  textKey?: string;
  needsRest?: boolean;
  restLabel?: string;
  showRestCue?: boolean;
  onShowRest?: () => void;
};

export function ReadFirstButton({
  textKey,
  needsRest = false,
  restLabel,
  showRestCue = false,
  onShowRest,
  onClick,
  onKeyDown,
  disabled,
  type,
  className,
  leadingIcon,
  children,
  "aria-label": ariaLabel,
  ...props
}: ReadFirstButtonProps) {
  const showRestLabel = useShowRestLabel();
  const delayMs = useContext(ReadFirstPressDelay);
  const read = useTextRead(textKey);
  const unread = needsRest || read === false;
  const pending = !unread && textKey !== undefined && read === undefined;
  const readToken = unread ? "unread" : read === true ? "read" : "pending";
  const holdKey =
    textKey === undefined && !needsRest ? "" : `${textKey ?? ""}:${readToken}`;
  const shownAt = useRef(0);
  const hadGuard = useRef(false);

  useLayoutEffect(() => {
    if (unread || (textKey !== undefined && read !== true)) {
      hadGuard.current = true;
      shownAt.current = performance.now();
    } else if (hadGuard.current) {
      shownAt.current = performance.now();
    }
  }, [holdKey, unread, textKey, read]);

  const handleClick: NonNullable<ButtonProps["onClick"]> = (event, details) => {
    if (unread) {
      event.preventDefault();
      if (onShowRest) onShowRest();
      else if (textKey) showRest(textKey);
      return;
    }
    if (pending) {
      event.preventDefault();
      return;
    }
    if (
      (textKey !== undefined || hadGuard.current) &&
      event.detail > 0 &&
      performance.now() - shownAt.current < delayMs
    ) {
      event.preventDefault();
      return;
    }
    onClick?.(event, details);
  };

  const handleKeyDown: NonNullable<ButtonProps["onKeyDown"]> = (event) => {
    if (
      (textKey !== undefined || needsRest || hadGuard.current) &&
      event.repeat &&
      (event.key === "Enter" || event.key === " ")
    ) {
      event.preventDefault();
      return;
    }
    onKeyDown?.(event);
  };

  return (
    <Button
      {...props}
      {...(pending && {
        "aria-busy": true,
        "aria-disabled": true,
      })}
      className={cx(className, pending && css.pending)}
      type={unread ? "button" : type}
      disabled={unread ? false : disabled}
      aria-label={unread ? undefined : ariaLabel}
      leadingIcon={unread && showRestCue ? ArrowDown : leadingIcon}
      onClick={handleClick}
      onKeyDown={handleKeyDown}
    >
      {unread ? (restLabel ?? showRestLabel) : children}
    </Button>
  );
}
