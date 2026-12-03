import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import styles from "./spinner.module.css";

export type SpinnerProps = PartProps<"span"> & {
  size?: "sm" | "md";
  label?: string;
};

export function Spinner({
  size = "sm",
  label,
  render,
  className,
  ...props
}: SpinnerProps) {
  const own = {
    className: partClassName(styles.spinner, className),
    "data-size": size,
    "aria-hidden": label ? undefined : true,
    "aria-label": label,
    role: label ? "status" : undefined,
  };
  return renderElement("span", mergeProps(own, props), render);
}
