"use client";

import { mergeProps } from "@ui-sdk/react/primitive";
import {
  SegmentedControl as UiSegmentedControl,
  SegmentedControlIndicator as UiSegmentedControlIndicator,
  SegmentedControlItem as UiSegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import styles from "./segmented-control.module.css";

export type SegmentedControlProps = Omit<
  ComponentProps<typeof UiSegmentedControl>,
  "className"
> & {
  className?: string;
  variant?: "grouping" | "preferences";
  size?: "page-action" | "touch";
};

function observeChoiceFit(group: HTMLElement | null) {
  const view = group?.ownerDocument.defaultView;
  if (!group || !view) return;
  const narrow = view.matchMedia("(width < 640px)");
  let frame = 0;
  const measure = () => {
    // Test the equal-width grid even when its last measurement requested a wrap.
    group.removeAttribute("data-wrap-choices");
    if (!narrow.matches) return;
    const overflow = Array.from(group.children).some(
      (item) =>
        item.classList.contains(String(styles.item)) &&
        item.scrollWidth > item.clientWidth,
    );
    group.toggleAttribute("data-wrap-choices", overflow);
  };
  const schedule = () => {
    view.cancelAnimationFrame(frame);
    frame = view.requestAnimationFrame(measure);
  };
  const resize = new ResizeObserver(schedule);
  resize.observe(group);
  const probe = group.querySelector(`.${String(styles.fontProbe)}`);
  if (probe) resize.observe(probe);
  const content = new MutationObserver(schedule);
  content.observe(group, {
    subtree: true,
    childList: true,
    characterData: true,
  });
  const fonts = group.ownerDocument.fonts;
  fonts.addEventListener("loadingdone", schedule);
  narrow.addEventListener("change", schedule);
  measure();
  return () => {
    view.cancelAnimationFrame(frame);
    resize.disconnect();
    content.disconnect();
    fonts.removeEventListener("loadingdone", schedule);
    narrow.removeEventListener("change", schedule);
    group.removeAttribute("data-wrap-choices");
  };
}

export function SegmentedControl({
  children,
  className,
  orientation,
  variant,
  size,
  ...props
}: SegmentedControlProps) {
  const responsive = !variant && orientation !== "vertical";
  const probe = <span aria-hidden="true" className={styles.fontProbe} />;
  return (
    <UiSegmentedControl
      {...mergeProps({ ref: responsive ? observeChoiceFit : undefined }, props)}
      orientation={orientation}
      data-variant={variant}
      data-size={size}
      className={cx(styles.root, className)}
    >
      {!responsive ? (
        children
      ) : typeof children === "function" ? (
        (state) => (
          <>
            {children(state)}
            {probe}
          </>
        )
      ) : (
        <>
          {children}
          {probe}
        </>
      )}
    </UiSegmentedControl>
  );
}

export type SegmentedControlItemProps = Omit<
  ComponentProps<typeof UiSegmentedControlItem>,
  "className"
> & { className?: string };

export type SegmentedControlIndicatorProps = Omit<
  ComponentProps<typeof UiSegmentedControlIndicator>,
  "className"
> & { className?: string };

export function SegmentedControlIndicator({
  className,
  ...props
}: SegmentedControlIndicatorProps) {
  return (
    <UiSegmentedControlIndicator
      {...props}
      className={cx(styles.indicator, className)}
    />
  );
}

export function SegmentedControlItem({
  value,
  className,
  ...props
}: SegmentedControlItemProps) {
  return (
    <UiSegmentedControlItem
      value={value}
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.item, className)}
    />
  );
}
