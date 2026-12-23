"use client";

import { mergeProps } from "@ui-sdk/react/primitive";
import { Textarea as UiTextarea } from "@ui-sdk/react/textarea";
import type { ComponentProps, CSSProperties } from "react";
import { cx } from "../../styles/cx";
import { focusOriginProps } from "../input/focus-origin";
import styles from "./textarea.module.css";

export type TextareaProps = Omit<
  ComponentProps<typeof UiTextarea>,
  "className"
> & {
  className?: string;
  size?: "md" | "lg";
  variant?: "document-title" | "document-summary";
  /** Caps auto-resizing at this many lines. The native rows prop sets the minimum. */
  maxRows?: number;
};

export function Textarea({
  className,
  rows = 3,
  maxRows = 8,
  autoResize = true,
  size = "md",
  variant,
  style,
  ...props
}: TextareaProps) {
  const bounds = {
    "--textarea-min-rows": rows,
    "--textarea-max-rows": Math.max(rows, maxRows),
  } as CSSProperties;

  return (
    <UiTextarea
      dir="auto"
      {...mergeProps(focusOriginProps, props)}
      autoResize={autoResize}
      rows={rows}
      data-size={size}
      data-variant={variant}
      className={cx(styles.textarea, className)}
      style={
        typeof style === "function"
          ? (state) => ({ ...bounds, ...style(state) })
          : { ...bounds, ...style }
      }
    />
  );
}
