"use client";

import { DialogDescription as UiDialogDescription } from "@ui-sdk/react/dialog";
import { mergeProps } from "@ui-sdk/react/primitive";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { useOverflowProps } from "../../styles/overflow";
import styles from "./dialog.module.css";

export type DialogDescriptionProps = Omit<
  ComponentProps<typeof UiDialogDescription>,
  "className"
> & { className?: string };

export function DialogDescription({
  className,
  ...props
}: DialogDescriptionProps) {
  const overflow = useOverflowProps();
  return (
    <UiDialogDescription
      {...mergeProps(nativeFocusOriginProps, overflow, props)}
      className={cx(styles.description, className)}
    />
  );
}
