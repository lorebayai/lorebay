import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import styles from "./dialog.module.css";

export type DialogHeaderProps = PartProps<"div"> & {
  leadingAction?: boolean;
};

export function DialogHeader({
  render,
  className,
  leadingAction,
  ...props
}: DialogHeaderProps) {
  const own = {
    "data-slot": "dialog-header",
    "data-leading-action": leadingAction || undefined,
    className: partClassName(styles.header, className),
  };
  return renderElement("div", mergeProps(own, props), render, {});
}
