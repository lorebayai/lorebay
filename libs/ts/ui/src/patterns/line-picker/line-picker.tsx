"use client";

import {
  Listbox,
  ListboxItem,
  ListboxItemIndicator,
} from "@ui-sdk/react/listbox";
import { Check } from "lucide-react";
import type { ReactNode } from "react";
import { useId, useLayoutEffect, useRef } from "react";
import { useTranslations } from "#translator";
import type { Translate } from "../../../messages";
import { useFormats, type Formats } from "../../format";
import { Icon } from "../../icon";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import { observeBlockScrollEdges } from "../../styles/scroll-edges";
import styles from "./line-picker.module.css";

/** Line numbers, counted from 1, with both ends included. */
export type LineRange = { first: number; last: number };

export type LinePickerProps = {
  label: string;
  lines: readonly string[];
  value: LineRange | null;
  onValueChange: (value: LineRange | null) => void;
  readOnly?: boolean;
  className?: string;
};

function numbersIn(range: LineRange | null) {
  return range
    ? Array.from(
        { length: range.last - range.first + 1 },
        (_, index) => range.first + index,
      )
    : [];
}

function span(numbers: readonly number[]): LineRange | null {
  return numbers.length
    ? { first: Math.min(...numbers), last: Math.max(...numbers) }
    : null;
}

function press(range: LineRange | null, line: number): LineRange | null {
  if (!range || range.first !== range.last) return { first: line, last: line };
  return range.first === line ? null : span([range.first, line]);
}

function guidance(
  range: LineRange | null,
  t: Translate,
  number: Formats["number"],
) {
  if (!range) return t("ui.patterns.linePicker.chooseFirst");
  return range.first === range.last
    ? t("ui.patterns.linePicker.lineSelected", {
        line: number(range.first, { useGrouping: false }),
      })
    : t("ui.patterns.linePicker.rangeSelected", {
        first: number(range.first, { useGrouping: false }),
        last: number(range.last, { useGrouping: false }),
      });
}

/** Allows long slash-delimited tokens like URLs to wrap cleanly after single slashes. */
function breakableText(text: string): ReactNode {
  if (!text.includes("/")) return text;
  const parts: ReactNode[] = [];
  let start = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (text[i] !== "/") continue;
    const prev = text[i - 1];
    const next = text[i + 1];
    if (prev === "/" || next === "/" || !next || /\s/.test(next)) continue;
    parts.push(text.slice(start, i + 1), <wbr key={i} />);
    start = i + 1;
  }
  if (!parts.length) return text;
  if (start < text.length) parts.push(text.slice(start));
  return parts;
}

/** Picks consecutive numbered lines by their first and last line. */
export function LinePicker({
  label,
  lines,
  value,
  onValueChange,
  readOnly,
  className,
}: LinePickerProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const guidanceId = useId();
  const listRef = useRef<HTMLDivElement>(null);
  const selected = numbersIn(value);

  useLayoutEffect(() => {
    const element = listRef.current;
    if (!element) return;
    return observeBlockScrollEdges(element);
  }, []);

  return (
    <div className={cx(styles.picker, className)}>
      <p id={guidanceId} className={styles.guidance} role="status">
        <bdi dir="auto">{guidance(value, t, number)}</bdi>
      </p>
      <div className={styles.linesFrame}>
        <Listbox
          ref={listRef}
          multiple
          activation="manual"
          loop={false}
          readOnly={readOnly}
          aria-label={label}
          aria-describedby={guidanceId}
          className={styles.lines}
          value={selected}
          onValueChange={(next, { reason }) => {
            const changed = [
              ...next.filter((line) => !selected.includes(line)),
              ...selected.filter((line) => !next.includes(line)),
            ];
            const [line] = changed;
            onValueChange(
              reason === "item-press" &&
                changed.length === 1 &&
                line !== undefined
                ? press(value, line)
                : span(next),
            );
          }}
        >
          {lines.map((text, index) => (
            <ListboxItem
              key={index + 1}
              value={index + 1}
              label={text}
              className={styles.line}
            >
              <span className={styles.number}>
                {number(index + 1, { useGrouping: false })}
              </span>
              <span className={styles.text} dir="auto">
                {text.trim() ? (
                  breakableText(text)
                ) : (
                  <VisuallyHidden>
                    {t("ui.patterns.linePicker.blankLine")}
                  </VisuallyHidden>
                )}
              </span>
              <ListboxItemIndicator className={styles.check} keepMounted>
                <Icon icon={Check} />
              </ListboxItemIndicator>
            </ListboxItem>
          ))}
        </Listbox>
      </div>
    </div>
  );
}
