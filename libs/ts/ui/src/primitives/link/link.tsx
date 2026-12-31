"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import styles from "./link.module.css";

export type LinkProps = PartProps<"a"> & {
  variant?:
    "interface" | "prose" | "ink" | "inline" | "quiet" | "place" | "action";
};

export function Link({
  variant = "interface",
  render,
  className,
  ...props
}: LinkProps) {
  const own = {
    ...nativeFocusOriginProps,
    className: partClassName(styles.link, className),
    "data-variant": variant,
  };
  return renderElement("a", mergeProps(own, props), render);
}
