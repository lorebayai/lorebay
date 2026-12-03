import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import styles from "../../styles/visually-hidden.module.css";

export type VisuallyHiddenProps = PartProps<"span">;

export function VisuallyHidden({
  render,
  className,
  ...props
}: VisuallyHiddenProps) {
  const own = { className: partClassName(styles.visuallyHidden, className) };
  return renderElement("span", mergeProps(own, props), render);
}
