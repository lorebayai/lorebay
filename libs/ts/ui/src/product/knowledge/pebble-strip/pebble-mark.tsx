import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./pebble-mark.module.css";

export type PebbleState =
  "current" | "changed" | "waiting" | "proposed" | "due" | "broken";

export type PebbleMarkProps = Omit<PartProps<"span">, "children"> & {
  state?: PebbleState;
  rule?: boolean;
};

export function PebbleMark({
  state = "current",
  rule = false,
  className,
  render,
  ...props
}: PebbleMarkProps) {
  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.mark, className),
        "data-state": state,
        "data-variant": rule ? "rule" : "entry",
        "aria-hidden": true,
      },
      props,
    ),
    render,
  );
}
