import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./or-divider.module.css";

export type OrDividerProps = PartProps<"div">;

export function OrDivider({
  render,
  className,
  children,
  ...props
}: OrDividerProps) {
  const own = {
    className: partClassName(styles.divider, className),
    children: (state: object) => (
      <span className={styles.label}>
        {typeof children === "function" ? children(state) : children}
      </span>
    ),
  };
  return renderElement("div", mergeProps(own, props), render);
}
