"use client";

import { useTranslations } from "#translator";
import {
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
} from "react";
import { Button, type ButtonProps } from "../../../primitives/button";
import css from "./read-first.module.css";

const DEFAULT_PRESS_DELAY_MS = 600;
const SCROLL_STEP_RATIO = 0.7;
const MIN_SCROLL_STEP_PX = 48;
const VISIBLE_OPACITY_FLOOR = 0.99;
const RAPID_SCROLL_WINDOW_MS = 500;

export const ReadFirstPressDelay = createContext(DEFAULT_PRESS_DELAY_MS);

const readState = new Map<string, boolean>();
const mounted = new Map<string, Set<HTMLElement>>();
const listeners = new Set<() => void>();
let lastShowRestAt = 0;
let currentScope = "";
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

export function setReadFirstScope(scope: string) {
  if (currentScope === scope) return;
  currentScope = scope;
  readState.clear();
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

export function markTextRead(textKey: string) {
  setState(textKey, true);
}

export function markTextUnread(textKey: string) {
  setState(textKey, false);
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
    if (!(effect instanceof KeyframeEffect) || !effect.target) return false;
    return effect.target === el || effect.target.contains(el);
  });
}

function isHiddenOrClipped(el: HTMLElement): boolean {
  if (
    el.closest(
      "[inert], [hidden], [aria-hidden='true'], [data-starting-style], [data-ending-style], [data-closed]",
    )
  )
    return true;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return true;
  let node: HTMLElement | null = el;
  while (node && node !== el.ownerDocument.body) {
    const style = getComputedStyle(node);
    if (
      style.display === "none" ||
      style.visibility === "hidden" ||
      style.visibility === "collapse" ||
      Number(style.opacity) < VISIBLE_OPACITY_FLOOR
    )
      return true;
    if (node !== el && style.overflowY !== "visible") {
      const box = node.getBoundingClientRect();
      if (rect.bottom <= box.top + 1 || rect.top >= box.bottom - 1) return true;
    }
    node = node.parentElement;
  }
  return false;
}

function insideScrollAncestors(el: HTMLElement): boolean {
  const rect = el.getBoundingClientRect();
  let node = el.parentElement;
  while (node && node !== el.ownerDocument.body) {
    if (getComputedStyle(node).overflowY !== "visible") {
      const box = node.getBoundingClientRect();
      if (rect.bottom <= box.top + 1 || rect.top >= box.bottom - 1)
        return false;
    }
    node = node.parentElement;
  }
  return true;
}

/** Returns true when visibly uncovered, false when unread, undefined while settling. */
function evaluateMarker(el: HTMLElement): boolean | undefined {
  if (!el.isConnected) return false;
  if (
    el.closest(
      "[inert], [hidden], [aria-hidden='true'], [data-starting-style], [data-ending-style], [data-closed]",
    )
  )
    return isAnimating(el) ? undefined : false;
  if (isAnimating(el)) return insideScrollAncestors(el) ? undefined : false;
  if (isHiddenOrClipped(el)) return false;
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
    if (
      el.isConnected &&
      !el.closest("[inert], [hidden], [aria-hidden='true'], [data-closed]")
    )
      return el;
  }
  return undefined;
}

function canScrollDown(el: Element): boolean {
  return (
    el.scrollHeight > el.clientHeight + 1 &&
    el.scrollTop + el.clientHeight < el.scrollHeight - 1
  );
}

function scrollTargetFor(el: HTMLElement): Element | null {
  let node = el.parentElement;
  while (node && node !== el.ownerDocument.body) {
    if (isScrollableY(node) && canScrollDown(node)) return node;
    node = node.parentElement;
  }
  const doc = el.ownerDocument.scrollingElement;
  return doc && canScrollDown(doc) ? doc : null;
}

export function showRest(textKey: string): boolean {
  const el = pickMarker(textKey);
  if (!el) return false;
  const win = el.ownerDocument.defaultView;
  const reduced =
    (win?.matchMedia("(prefers-reduced-motion: reduce)").matches ?? false) ||
    el.ownerDocument.documentElement.dataset.motion === "reduce";
  const now = performance.now();
  const rapid = now - lastShowRestAt < RAPID_SCROLL_WINDOW_MS;
  lastShowRestAt = now;
  const behavior: ScrollBehavior = reduced || rapid ? "auto" : "smooth";
  const rect = el.getBoundingClientRect();
  if (rect.top < 0) {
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
  el.focus({ preventScroll: true });
  return true;
}

export function TextEnd({
  textKey,
  onRead,
}: {
  textKey: string;
  onRead?: () => void;
}) {
  const t = useTranslations();
  const ref = useRef<HTMLDivElement>(null);
  const onReadRef = useRef(onRead);
  useLayoutEffect(() => {
    onReadRef.current = onRead;
  });
  const read = useTextRead(textKey) === true;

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
      onReadRef.current?.();
      return () => {
        set.delete(el);
        if (set.size === 0) mounted.delete(textKey);
      };
    }

    let frame = 0;
    let intersecting = false;
    let stopped = false;

    const tick = () => {
      if (stopped || isTextRead(textKey)) return;
      const result = evaluateMarker(el);
      if (result === true) {
        setState(textKey, true);
        onReadRef.current?.();
        stopped = true;
        return;
      }
      if (result === false) setState(textKey, false);
      if (intersecting || result === undefined) {
        frame = requestAnimationFrame(tick);
      }
    };

    const run = () => {
      if (stopped || isTextRead(textKey)) return;
      const result = evaluateMarker(el);
      if (result === true) {
        setState(textKey, true);
        onReadRef.current?.();
        stopped = true;
        return;
      }
      if (result === false) setState(textKey, false);
      if ((intersecting || result === undefined) && !frame) {
        frame = requestAnimationFrame(tick);
      }
    };

    run();
    const observer =
      typeof IntersectionObserver === "function"
        ? new IntersectionObserver((entries) => {
            intersecting = entries.some((entry) => entry.isIntersecting);
            frame = 0;
            run();
          })
        : null;
    observer?.observe(el);
    const doc = el.ownerDocument;
    const onScrollOrResize = () => {
      if (frame) {
        cancelAnimationFrame(frame);
        frame = 0;
      }
      run();
    };
    doc.addEventListener("scroll", onScrollOrResize, {
      capture: true,
      passive: true,
    });
    doc.defaultView?.addEventListener("resize", onScrollOrResize, {
      passive: true,
    });
    return () => {
      stopped = true;
      if (frame) cancelAnimationFrame(frame);
      observer?.disconnect();
      doc.removeEventListener("scroll", onScrollOrResize, true);
      doc.defaultView?.removeEventListener("resize", onScrollOrResize);
      set.delete(el);
      if (set.size === 0) mounted.delete(textKey);
    };
  }, [read, textKey]);

  return (
    <div
      ref={ref}
      className={css.end}
      role="note"
      tabIndex={read ? -1 : 0}
      data-text-end=""
      onFocus={() => {
        const el = ref.current;
        if (!el || el.closest("[inert], [hidden], [data-closed]")) return;
        setState(textKey, true);
        onReadRef.current?.();
      }}
    >
      <span className={css.label}>{t("ui.shared.readFirst.endOfText")}</span>
    </div>
  );
}

export type ReadFirstButtonProps = ButtonProps & {
  textKey?: string;
  onShowRest?: () => void;
};

export function useShowRestLabel(): string {
  const t = useTranslations();
  return t("ui.shared.readFirst.showRest");
}

export function ReadFirstButton({
  textKey,
  onShowRest,
  onClick,
  onKeyDown,
  disabled,
  type,
  children,
  "aria-label": ariaLabel,
  ...props
}: ReadFirstButtonProps) {
  const t = useTranslations();
  const delayMs = useContext(ReadFirstPressDelay);
  const read = useTextRead(textKey);
  const readToken =
    read === true ? "read" : read === false ? "unread" : "pending";
  const holdKey = textKey === undefined ? "" : `${textKey}:${readToken}`;
  const shownAt = useRef(0);

  useLayoutEffect(() => {
    shownAt.current = performance.now();
  }, [holdKey]);

  if (textKey === undefined) {
    return (
      <Button
        {...props}
        type={type}
        disabled={disabled}
        aria-label={ariaLabel}
        onClick={onClick}
        onKeyDown={onKeyDown}
      >
        {children}
      </Button>
    );
  }

  const handleClick: NonNullable<ButtonProps["onClick"]> = (event, details) => {
    if (read === undefined) {
      event.preventDefault();
      return;
    }
    if (!read) {
      event.preventDefault();
      if (onShowRest) onShowRest();
      else showRest(textKey);
      return;
    }
    if (event.detail > 0 && performance.now() - shownAt.current < delayMs) {
      event.preventDefault();
      return;
    }
    onClick?.(event, details);
  };

  const handleKeyDown: NonNullable<ButtonProps["onKeyDown"]> = (event) => {
    if (event.repeat && (event.key === "Enter" || event.key === " ")) {
      event.preventDefault();
      return;
    }
    onKeyDown?.(event);
  };

  const unread = read === false;
  return (
    <Button
      {...props}
      type={unread ? "button" : type}
      disabled={unread ? false : disabled}
      aria-label={unread ? undefined : ariaLabel}
      onClick={handleClick}
      onKeyDown={handleKeyDown}
    >
      {unread ? t("ui.shared.readFirst.showRest") : children}
    </Button>
  );
}
