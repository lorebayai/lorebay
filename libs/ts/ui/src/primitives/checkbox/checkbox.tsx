"use client";

import { mergeProps } from "@ui-sdk/react/primitive";
import {
  Checkbox as UiCheckbox,
  CheckboxIndicator as UiCheckboxIndicator,
} from "@ui-sdk/react/checkbox";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import styles from "./checkbox.module.css";
import { Check, Minus } from "lucide-react";
import { Icon } from "../../icon";
export type CheckboxProps = Omit<
  ComponentProps<typeof UiCheckbox>,
  "className"
> & { className?: string };

export function Checkbox({ className, ...props }: CheckboxProps) {
  return (
    <UiCheckbox
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.checkbox, className)}
    />
  );
}

export type CheckboxIndicatorProps = Omit<
  ComponentProps<typeof UiCheckboxIndicator>,
  "className"
> & { className?: string };

export function CheckboxIndicator({
  className,
  children,
  ...props
}: CheckboxIndicatorProps) {
  return (
    <UiCheckboxIndicator {...props} className={cx(styles.indicator, className)}>
      {(state) =>
        children === undefined ? (
          <Icon icon={state.indeterminate ? Minus : Check} />
        ) : typeof children === "function" ? (
          children(state)
        ) : (
          children
        )
      }
    </UiCheckboxIndicator>
  );
}
