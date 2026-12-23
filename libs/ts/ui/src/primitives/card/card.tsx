"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import styles from "./card.module.css";
export type CardProps = PartProps<"div"> & {
  size?: "default" | "tight";
  variant?: "board-task";
};

export type CardTitleProps = PartProps<"h2"> & {
  level?: 2 | 3 | 4;
  variant?: "record" | "question";
};

export function CardTitle({
  level = 2,
  variant,
  render,
  className,
  ...props
}: CardTitleProps) {
  const element = `h${String(level)}` as `h${typeof level}`;
  return renderElement(
    element,
    mergeProps(
      {
        className: partClassName(styles.title, className),
        "data-variant": variant,
        dir: "auto",
      },
      props,
    ),
    render,
  );
}

export function Card({
  render,
  className,
  size = "default",
  variant,
  ...props
}: CardProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.card, className),
        "data-size": size,
        "data-variant": variant,
      },
      nativeFocusOriginProps,
      props,
    ),
    render,
  );
}
