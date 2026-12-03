import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import styles from "./skeleton.module.css";
export type SkeletonProps = PartProps<"div"> & {
  shape?: "text" | "circle" | "block" | "sheet";
};
export function Skeleton({
  shape = "text",
  render,
  className,
  ...props
}: SkeletonProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.skeleton, className),
        "data-variant": shape,
        "aria-hidden": true,
      },
      props,
    ),
    render,
  );
}
