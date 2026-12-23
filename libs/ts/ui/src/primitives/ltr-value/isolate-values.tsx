import type { ReactNode } from "react";
import { LtrValue } from "./ltr-value";
import styles from "./ltr-value.module.css";

// Request numbers, object keys, money and percentages.
const value =
  /(#\d+|\b[A-Z]{1,3}-\d+\b|[-+−]?[$€£¥]\d(?:[\d,.]*\d)?(?:[kKMB]\b)?|[-+−]?\d(?:[\d,.]*\d)?%)/u;

/** Keeps each ID and amount in free text whole and left-to-right. */
export function isolateValues(text: string): ReactNode {
  return text.split(value).map((part, index) =>
    index % 2 ? (
      <LtrValue key={index} className={styles.whole}>
        {part}
      </LtrValue>
    ) : (
      part
    ),
  );
}
