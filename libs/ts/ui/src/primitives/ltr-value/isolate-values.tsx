import type { ReactNode } from "react";
import { LtrValue } from "./ltr-value";
import styles from "./ltr-value.module.css";

// Request numbers, object keys, money and percentages.
const value =
  /(?<![\w/?=&.#-])(#\d+|[A-Z]{1,3}-\d+|[-+−]?[$€£¥]\d(?:[\d,.]*\d)?(?:[kKMB]\b)?|[-+−]?\d(?:[\d,.]*\d)?%)(?![\w-]|[.,]\d)/u;

/** Keeps each ID and amount in free text left-to-right. */
export function isolateValues(
  text: string,
  key = "",
  wrap = false,
): ReactNode[] {
  return text.split(value).map((part, index) =>
    index % 2 ? (
      <LtrValue
        key={`${key}-${String(index)}`}
        className={wrap ? undefined : styles.whole}
      >
        {part}
      </LtrValue>
    ) : (
      part
    ),
  );
}
