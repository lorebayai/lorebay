"use client";

import {
  Field as UiField,
  FieldLabel as UiFieldLabel,
  FieldDescription as UiFieldDescription,
  FieldError as UiFieldError,
} from "@ui-sdk/react/field";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import styles from "./field.module.css";
import { CircleAlert } from "lucide-react";
import { Icon } from "../../icon";
export type FieldProps = Omit<ComponentProps<typeof UiField>, "className"> & {
  className?: string;
  variant?: "identity-editor" | "numeric-setting";
};

export function Field({ className, variant, ...props }: FieldProps) {
  return (
    <UiField
      {...props}
      data-variant={variant}
      className={cx(styles.field, className)}
    />
  );
}

export type FieldLabelProps = Omit<
  ComponentProps<typeof UiFieldLabel>,
  "className"
> & { className?: string };

export function FieldLabel({ className, ...props }: FieldLabelProps) {
  return <UiFieldLabel {...props} className={cx(styles.label, className)} />;
}

export type FieldDescriptionProps = Omit<
  ComponentProps<typeof UiFieldDescription>,
  "className"
> & { className?: string };

export function FieldDescription({
  className,
  ...props
}: FieldDescriptionProps) {
  return (
    <UiFieldDescription
      dir="auto"
      {...props}
      className={cx(styles.description, className)}
    />
  );
}

export type FieldErrorProps = Omit<
  ComponentProps<typeof UiFieldError>,
  "className"
> & { className?: string };

export function FieldError({ className, children, ...props }: FieldErrorProps) {
  return (
    <UiFieldError {...props} className={cx(styles.error, className)}>
      {(state) => (
        <>
          <Icon icon={CircleAlert} />
          <span dir="auto">
            {typeof children === "function"
              ? children(state)
              : (children ?? state.message)}
          </span>
        </>
      )}
    </UiFieldError>
  );
}
