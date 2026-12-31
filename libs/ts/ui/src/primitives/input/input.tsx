"use client";

import { Input as UiInput } from "@ui-sdk/react/input";
import { mergeProps } from "@ui-sdk/react/primitive";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import { focusOriginProps } from "./focus-origin";
import styles from "./input.module.css";

export { useScalarLimit } from "./use-scalar-limit";

export type InputProps = Omit<
  ComponentProps<typeof UiInput>,
  "className" | "size"
> & { className?: string; size?: "sm" | "md" };

export function Input({ className, size = "md", ...props }: InputProps) {
  return (
    <UiInput
      {...mergeProps(focusOriginProps, props)}
      data-size={size}
      className={cx(styles.input, className)}
    />
  );
}
