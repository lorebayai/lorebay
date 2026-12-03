"use client";

import { AlertDialogDescription as UiAlertDialogDescription } from "@ui-sdk/react/alert-dialog";
import { mergeProps } from "@ui-sdk/react/primitive";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { useOverflowProps } from "../../styles/overflow";
import styles from "./alert-dialog.module.css";

export type AlertDialogDescriptionProps = Omit<
  ComponentProps<typeof UiAlertDialogDescription>,
  "className"
> & { className?: string };

export function AlertDialogDescription({
  className,
  ...props
}: AlertDialogDescriptionProps) {
  const overflow = useOverflowProps();
  return (
    <UiAlertDialogDescription
      {...mergeProps(nativeFocusOriginProps, overflow, props)}
      className={cx(styles.description, className)}
    />
  );
}
