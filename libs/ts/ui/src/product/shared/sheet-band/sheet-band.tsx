import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./sheet-band.module.css";

/** What a decision changes, filled edge to edge across a sheet that sets `--sheet-pad`. */
export function SheetBand({ render, className, ...props }: PartProps<"div">) {
  const own = { className: partClassName(styles.band, className) };
  return renderElement("div", mergeProps(own, props), render);
}
