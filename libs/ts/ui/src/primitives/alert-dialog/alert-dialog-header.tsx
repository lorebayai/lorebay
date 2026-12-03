import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import styles from "./alert-dialog.module.css";

export type AlertDialogHeaderProps = PartProps<"div">;

export function AlertDialogHeader({
  render,
  className,
  ...props
}: AlertDialogHeaderProps) {
  const own = {
    "data-slot": "alert-dialog-header",
    className: partClassName(styles.header, className),
  };
  return renderElement("div", mergeProps(own, props), render, {});
}
