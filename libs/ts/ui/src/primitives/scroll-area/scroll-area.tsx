"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  ScrollArea as UiScrollArea,
  ScrollAreaContent as UiScrollAreaContent,
  ScrollAreaViewport as UiScrollAreaViewport,
} from "@ui-sdk/react/scroll-area";
import { ChevronLeft, ChevronRight } from "lucide-react";
import {
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  type ComponentProps,
  type FocusEvent,
  type KeyboardEvent,
} from "react";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import { IconButton } from "../icon-button";
import styles from "./scroll-area.module.css";

const ViewportRef = createContext<{ current: HTMLDivElement | null } | null>(
  null,
);

function tileStep(viewport: HTMLDivElement) {
  const style = getComputedStyle(viewport);
  return (
    parseFloat(style.getPropertyValue("--shelf-tile-width")) +
    parseFloat(style.getPropertyValue("--shelf-gap"))
  );
}

function fitTiles(viewport: HTMLDivElement, root: HTMLElement) {
  const style = getComputedStyle(viewport);
  const width = viewport.clientWidth - parseFloat(style.paddingInlineStart);
  const gap = parseFloat(style.getPropertyValue("--shelf-gap"));
  const ideal = parseFloat(style.getPropertyValue("--scroll-area-width"));
  const min = parseFloat(
    style.getPropertyValue("--scroll-area-narrow-tile-width"),
  );
  const max = parseFloat(
    style.getPropertyValue("--scroll-area-wide-tile-width"),
  );
  let best = ideal;
  let bestScore = Infinity;
  for (let tile = min; tile <= max; tile++) {
    const fraction = ((width + gap) / (tile + gap)) % 1;
    const score =
      fraction >= 0.35 && fraction <= 0.65
        ? Math.abs(tile - ideal)
        : 1000 + Math.abs(fraction - 0.5);
    if (score < bestScore) {
      best = tile;
      bestScore = score;
    }
  }
  root.style.setProperty("--shelf-tile-width", `${String(best)}px`);
}

function Paddle({
  direction,
  label,
  unavailable,
}: {
  direction: "previous" | "next";
  label: string;
  unavailable: boolean;
}) {
  const viewportRef = useContext(ViewportRef);
  const ref = useRef<HTMLButtonElement>(null);
  const previous = direction === "previous";

  useLayoutEffect(() => {
    const button = ref.current;
    if (unavailable && button?.ownerDocument.activeElement === button) {
      // A clicked paddle disappears at its endpoint, so focus stays in the shelf.
      viewportRef?.current?.focus({ preventScroll: true });
    }
  }, [unavailable, viewportRef]);

  return (
    <IconButton
      ref={ref}
      type="button"
      icon={previous ? ChevronLeft : ChevronRight}
      label={label}
      size="sm"
      className={styles.paddle}
      aria-disabled={unavailable || undefined}
      tabIndex={-1}
      data-direction={direction}
      onClick={() => {
        const viewport = viewportRef?.current;
        if (unavailable || !viewport) return;
        const step = tileStep(viewport);
        const distance = Math.max(step, viewport.clientWidth - step);
        const inlineDirection =
          getComputedStyle(viewport).direction === "rtl" ? -1 : 1;
        viewport.scrollBy({
          left: inlineDirection * (previous ? -distance : distance),
        });
      }}
    />
  );
}

export type ScrollAreaProps = Omit<
  ComponentProps<typeof UiScrollArea>,
  "className"
> & {
  className?: string;
  variant?: "peek" | "arrows";
  /** Shows every item in a grid and returns the shelf to its start. */
  expanded?: boolean;
  previousLabel?: string;
  nextLabel?: string;
};

export function ScrollArea({
  className,
  variant = "peek",
  expanded = false,
  previousLabel,
  nextLabel,
  children,
  ...props
}: ScrollAreaProps) {
  const t = useTranslations();
  const previousText = previousLabel ?? t("ui.primitives.scrollArea.previous");
  const nextText = nextLabel ?? t("ui.primitives.scrollArea.next");
  const viewportRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    const root = viewport?.parentElement;
    if (!viewport || !root) return;
    const fit = () => {
      fitTiles(viewport, root);
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(viewport);
    return () => {
      observer.disconnect();
    };
  }, []);

  useLayoutEffect(() => {
    viewportRef.current?.scrollTo({ left: 0, behavior: "instant" });
  }, [expanded]);

  return (
    <ViewportRef.Provider value={viewportRef}>
      <UiScrollArea
        {...props}
        className={cx(styles.root, className)}
        data-variant={variant}
        data-expanded={expanded ? "" : undefined}
      >
        {(state) => (
          <>
            {variant === "arrows" && (
              <>
                <Paddle
                  direction="previous"
                  label={previousText}
                  unavailable={expanded || state.atStart}
                />
                <Paddle
                  direction="next"
                  label={nextText}
                  unavailable={expanded || state.atEnd}
                />
              </>
            )}
            {typeof children === "function" ? children(state) : children}
          </>
        )}
      </UiScrollArea>
    </ViewportRef.Provider>
  );
}

export type ScrollAreaViewportProps = Omit<
  ComponentProps<typeof UiScrollAreaViewport>,
  "className"
> & { className?: string };

function stepOnArrow(event: KeyboardEvent<HTMLDivElement>) {
  const viewport = event.currentTarget;
  if (
    event.defaultPrevented ||
    event.target !== viewport ||
    (event.key !== "ArrowLeft" && event.key !== "ArrowRight") ||
    viewport.scrollWidth <= viewport.clientWidth
  ) {
    return;
  }
  event.preventDefault();
  const step = tileStep(viewport);
  viewport.scrollBy({
    left: event.key === "ArrowRight" ? step : -step,
    behavior: "instant",
  });
}

function revealFocusedItem({
  currentTarget: viewport,
  target,
}: FocusEvent<HTMLDivElement>) {
  if (!target.matches(":focus-visible")) return;

  const item = target.closest('[data-slot="scroll-area-item"]');
  if (!item || item.closest('[data-slot="scroll-area-viewport"]') !== viewport)
    return;

  const { left: viewportLeft } = viewport.getBoundingClientRect();
  const left = viewportLeft + viewport.clientLeft;
  const right = left + viewport.clientWidth;
  const bounds = item.getBoundingClientRect();
  const focusStyle = getComputedStyle(target);
  const outline = Math.max(
    0,
    parseFloat(focusStyle.outlineWidth) + parseFloat(focusStyle.outlineOffset),
  );
  if (bounds.left - outline >= left && bounds.right + outline <= right) return;

  // Native focus can snap back to the preceding tile and clip the ring.
  const style = getComputedStyle(viewport);
  const distance =
    style.direction === "rtl"
      ? bounds.right - right + parseFloat(style.scrollPaddingRight)
      : bounds.left - left - parseFloat(style.scrollPaddingLeft);
  viewport.scrollBy({ left: distance, behavior: "instant" });
}

export function ScrollAreaViewport({
  className,
  ...props
}: ScrollAreaViewportProps) {
  const ref = useContext(ViewportRef);
  return (
    <UiScrollAreaViewport
      {...mergeProps(
        { role: "region", tabIndex: 0 },
        nativeFocusOriginProps,
        props,
        { ref, onFocus: revealFocusedItem, onKeyDown: stepOnArrow },
      )}
      className={cx(styles.viewport, className)}
    />
  );
}

export type ScrollAreaContentProps = Omit<
  ComponentProps<typeof UiScrollAreaContent>,
  "className"
> & { className?: string };

export function ScrollAreaContent({
  className,
  ...props
}: ScrollAreaContentProps) {
  return (
    <UiScrollAreaContent
      role="list"
      {...props}
      className={cx(styles.content, className)}
    />
  );
}

export type ScrollAreaItemProps = PartProps<"div">;

export function ScrollAreaItem({
  className,
  render,
  ...props
}: ScrollAreaItemProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        role: "listitem",
        "data-slot": "scroll-area-item",
        className: partClassName(styles.item, className),
      },
      props,
    ),
    render,
  );
}
