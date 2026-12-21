import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import styles from "./ltr-value.module.css";

export type LtrValueProps = PartProps<"bdi">;

export function LtrValue({ render, className, ...props }: LtrValueProps) {
  const own = { dir: "ltr", className: partClassName(styles.value, className) };
  return renderElement("bdi", mergeProps(own, props), render);
}
