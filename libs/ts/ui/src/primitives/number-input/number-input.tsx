"use client";

import {
  NumberInput as UiNumberInput,
  NumberInputGroup as UiNumberInputGroup,
  NumberInputControl as UiNumberInputControl,
  NumberInputDecrement as UiNumberInputDecrement,
  NumberInputIncrement as UiNumberInputIncrement,
} from "@ui-sdk/react/number-input";
import { mergeProps } from "@ui-sdk/react/primitive";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import { focusOriginProps } from "../input/focus-origin";
import styles from "./number-input.module.css";
import { Minus, Plus } from "lucide-react";
import { Icon } from "../../icon";
export type NumberInputProps = Omit<
  ComponentProps<typeof UiNumberInput>,
  "className"
> & { className?: string };

export function NumberInput({ className, ...props }: NumberInputProps) {
  return <UiNumberInput {...props} className={cx(styles.root, className)} />;
}

export type NumberInputGroupProps = Omit<
  ComponentProps<typeof UiNumberInputGroup>,
  "className"
> & { className?: string };

export function NumberInputGroup({
  className,
  ...props
}: NumberInputGroupProps) {
  return (
    <UiNumberInputGroup
      {...mergeProps(focusOriginProps, props)}
      className={cx(styles.group, className)}
    />
  );
}

export type NumberInputControlProps = Omit<
  ComponentProps<typeof UiNumberInputControl>,
  "className"
> & { className?: string };

export function NumberInputControl({
  className,
  ...props
}: NumberInputControlProps) {
  return (
    <UiNumberInputControl
      {...mergeProps(focusOriginProps, props)}
      className={cx(styles.control, className)}
    />
  );
}

export type NumberInputDecrementProps = Omit<
  ComponentProps<typeof UiNumberInputDecrement>,
  "className"
> & { className?: string };

export function NumberInputDecrement({
  className,
  children,
  ...props
}: NumberInputDecrementProps) {
  return (
    <UiNumberInputDecrement
      aria-label="Decrease value"
      {...props}
      className={cx(styles.stepper, className)}
    >
      {children ?? <Icon icon={Minus} />}
    </UiNumberInputDecrement>
  );
}

export type NumberInputIncrementProps = Omit<
  ComponentProps<typeof UiNumberInputIncrement>,
  "className"
> & { className?: string };

export function NumberInputIncrement({
  className,
  children,
  ...props
}: NumberInputIncrementProps) {
  return (
    <UiNumberInputIncrement
      aria-label="Increase value"
      {...props}
      className={cx(styles.stepper, className)}
    >
      {children ?? <Icon icon={Plus} />}
    </UiNumberInputIncrement>
  );
}
