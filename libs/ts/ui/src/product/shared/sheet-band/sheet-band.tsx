import type { ComponentProps } from "react";
import { cx } from "../../../styles/cx";
import styles from "./sheet-band.module.css";

/** What a decision changes, filled edge to edge across a sheet that sets `--sheet-pad`. */
export function SheetBand({ className, ...props }: ComponentProps<"div">) {
  return <div {...props} className={cx(styles.band, className)} />;
}
