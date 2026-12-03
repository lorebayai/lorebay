"use client";

import {
  Toolbar as UiToolbar,
  ToolbarButton as UiToolbarButton,
  ToolbarGroup as UiToolbarGroup,
  ToolbarSeparator as UiToolbarSeparator,
} from "@ui-sdk/react/toolbar";
import {
  useCallback,
  useLayoutEffect,
  useState,
  type ComponentProps,
  type Ref,
} from "react";
import { cx } from "../../styles/cx";
import styles from "./toolbar.module.css";

export type ToolbarProps = Omit<
  ComponentProps<typeof UiToolbar>,
  "className"
> & {
  className?: string;
  variant?: "persistent" | "phone";
};

export function Toolbar({
  className,
  variant = "persistent",
  ref,
  onFocus,
  ...props
}: ToolbarProps) {
  const [bar, setBar] = useState<HTMLDivElement | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const attach = useCallback(
    (node: HTMLDivElement | null) => {
      setBar(node);
      const cleanup = setRef(ref, node);
      if (typeof cleanup === "function")
        return () => {
          setBar(null);
          cleanup();
        };
    },
    [ref],
  );

  useLayoutEffect(() => {
    if (variant !== "phone" || !bar) return;
    const syncOverflow = () => {
      setHasMore(
        bar.scrollWidth - bar.clientWidth - Math.abs(bar.scrollLeft) > 2,
      );
    };
    const observer = new ResizeObserver(syncOverflow);
    observer.observe(bar);
    for (const child of bar.children) observer.observe(child);
    bar.addEventListener("scroll", syncOverflow, { passive: true });
    syncOverflow();
    return () => {
      observer.disconnect();
      bar.removeEventListener("scroll", syncOverflow);
    };
  }, [bar, variant]);

  return (
    <UiToolbar
      {...props}
      ref={attach}
      className={cx(styles.root, className)}
      data-variant={variant}
      data-overflow={variant === "phone" && hasMore ? "" : undefined}
      onFocus={(event) => {
        onFocus?.(event);
        if (
          variant !== "phone" ||
          event.target === event.currentTarget ||
          event.defaultPrevented
        )
          return;
        const item = event.target.getBoundingClientRect();
        const scrollport = event.currentTarget.getBoundingClientRect();
        const left = item.left - scrollport.left;
        const right = item.right - scrollport.right;
        if (left < 0 || right > 0)
          event.currentTarget.scrollBy(left < 0 ? left : right, 0);
      }}
    />
  );
}

function setRef<T>(ref: Ref<T> | undefined, node: T | null) {
  if (typeof ref === "function") return ref(node);
  if (ref) ref.current = node;
}

export type ToolbarButtonProps = Omit<
  ComponentProps<typeof UiToolbarButton>,
  "className"
> & {
  className?: string;
  variant?: "format" | "view";
};

export function ToolbarButton({
  className,
  variant = "format",
  ...props
}: ToolbarButtonProps) {
  return (
    <UiToolbarButton
      {...props}
      className={cx(styles.button, className)}
      data-variant={variant}
    />
  );
}

export type ToolbarGroupProps = Omit<
  ComponentProps<typeof UiToolbarGroup>,
  "className"
> & { className?: string; variant?: "view" };

export function ToolbarGroup({
  className,
  variant,
  ...props
}: ToolbarGroupProps) {
  return (
    <UiToolbarGroup
      {...props}
      className={cx(styles.group, className)}
      data-variant={variant}
    />
  );
}

export type ToolbarSeparatorProps = Omit<
  ComponentProps<typeof UiToolbarSeparator>,
  "className"
> & { className?: string };

export function ToolbarSeparator({
  className,
  ...props
}: ToolbarSeparatorProps) {
  return (
    <UiToolbarSeparator
      {...props}
      className={cx(styles.separator, className)}
    />
  );
}

export { createToolbarController } from "@ui-sdk/react/toolbar";
