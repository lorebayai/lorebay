"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useCallback } from "react";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { useOverflowProps } from "../../styles/overflow";
import { partClassName } from "../../styles/part-class-name";
import { scrollFadeClass, useBlockScrollFade } from "../scroll-area";
import styles from "./dialog.module.css";

export type DialogBodyProps = PartProps<"div"> & {
  scrollFade?: boolean;
};

export function DialogBody({
  className,
  render,
  scrollFade = false,
  ...props
}: DialogBodyProps) {
  const { ref: measureOverflow, ...overflow } = useOverflowProps();
  const fadeRef = useBlockScrollFade(scrollFade);
  const attach = useCallback(
    (element: HTMLDivElement | null) => {
      measureOverflow(element);
      fadeRef(element);
      return () => {
        measureOverflow(null);
        fadeRef(null);
      };
    },
    [fadeRef, measureOverflow],
  );
  return renderElement(
    "div",
    mergeProps(
      {
        "data-slot": "dialog-body",
        "data-scroll-fade": scrollFade ? "" : undefined,
        className: partClassName(
          cx(styles.body, scrollFade && scrollFadeClass),
          className,
        ),
        ref: attach,
      },
      nativeFocusOriginProps,
      overflow,
      props,
    ),
    render,
    {},
  );
}
