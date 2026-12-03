"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { useOverflowProps } from "../../styles/overflow";
import { partClassName } from "../../styles/part-class-name";
import styles from "./dialog.module.css";

export type DialogBodyProps = PartProps<"div">;

export function DialogBody({ className, render, ...props }: DialogBodyProps) {
  const overflow = useOverflowProps();
  return renderElement(
    "div",
    mergeProps(
      {
        "data-slot": "dialog-body",
        className: partClassName(styles.body, className),
      },
      nativeFocusOriginProps,
      overflow,
      props,
    ),
    render,
    {},
  );
}
