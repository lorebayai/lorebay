"use client";

import type { ReactNode } from "react";
import { useFormats } from "../../../format";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import styles from "./loss-rows.module.css";

type Fact = { id: string; text: ReactNode };

type CountedFact = {
  count: number;
  /** The complete localized sentence, including the count. */
  sentence: string;
};

export type LossRowItem = Fact &
  (
    | { count?: never; tone?: never; sentence?: never }
    | (CountedFact & { tone?: "loss" | "warning" })
  );

export type TakeoverItem = Fact & { face?: ReactNode };
export type TakeoverOverflow = Fact & CountedFact;

function Count({ count, sentence }: CountedFact) {
  const format = useFormats();
  return (
    <>
      <VisuallyHidden>{sentence}</VisuallyHidden>
      <bdi className={styles.count} aria-hidden="true">
        {format.number(count)}
      </bdi>
    </>
  );
}

export function LossRows({
  items,
  compact,
  layout,
}: {
  items: readonly LossRowItem[];
  compact?: boolean;
  layout?: "inline";
}) {
  const rows = items.filter(({ count }) => count !== 0);
  if (!rows.length) return null;

  return (
    <ul
      className={styles.rows}
      role="list"
      data-slot="loss-rows"
      data-compact={compact || undefined}
      data-layout={layout}
    >
      {rows.map(({ id, text, count, sentence, tone }) => (
        <li
          key={id}
          className={styles.row}
          data-tone={tone}
          data-counted={count !== undefined ? "" : undefined}
        >
          {count !== undefined && <Count count={count} sentence={sentence} />}
          <span
            className={styles.text}
            aria-hidden={count !== undefined || undefined}
          >
            {text}
          </span>
        </li>
      ))}
    </ul>
  );
}

const visibleTakeovers = 3;

export function TakeoverRows({
  people,
  overflow,
  compact,
}: {
  people: readonly TakeoverItem[];
  /** Counts the people summarized rather than shown individually. */
  overflow?: TakeoverOverflow;
  compact?: boolean;
}) {
  if (!people.length) return null;
  const remaining = overflow && overflow.count > 0 ? overflow : undefined;

  return (
    <ul
      className={styles.rows}
      role="list"
      data-slot="loss-rows"
      data-takeover=""
      data-compact={compact || undefined}
    >
      {(remaining ? people.slice(0, visibleTakeovers) : people).map(
        ({ id, face, text }) => (
          <li key={id} className={styles.row}>
            {!compact && face != null && (
              <span className={styles.face} aria-hidden="true">
                {face}
              </span>
            )}
            <span className={styles.text}>{text}</span>
          </li>
        ),
      )}
      {remaining && (
        <li className={styles.row}>
          <Count count={remaining.count} sentence={remaining.sentence} />
          <span className={styles.text} aria-hidden="true">
            {remaining.text}
          </span>
        </li>
      )}
    </ul>
  );
}
