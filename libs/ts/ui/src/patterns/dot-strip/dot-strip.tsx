"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Circle,
  CircleCheck,
  CircleDashed,
  CircleX,
  type LucideIcon,
} from "lucide-react";
import { useTranslations } from "#translator";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { Translate } from "../../../messages";
import { Icon } from "../../icon";
import { partClassName } from "../../styles/part-class-name";
import { FigureMark, FigureMarks, type FigureTableData } from "../figure";
import styles from "./dot-strip.module.css";

const glyphs: Partial<Record<DotStripAppearance, LucideIcon>> = {
  check: CircleCheck,
  cross: CircleX,
  open: Circle,
  missing: CircleDashed,
};

export type DotStripAppearance =
  | "check"
  | "cross"
  | "open"
  | "missing"
  | "positive"
  | "caution"
  | "negative"
  | "empty";

export interface DotStripCell {
  id: string;
  label: string;
  status: string;
  note?: string;
  current?: boolean;
  appearance?: DotStripAppearance;
  /** A decorative indicator supplied by the caller. */
  indicator?: ReactNode;
}

export interface DotStripLegendItem {
  id: string;
  label: string;
  appearance: DotStripAppearance;
}

export type DotStripProps = Omit<PartProps<"div">, "children"> & {
  name: string;
  /** Cells ordered from oldest to newest. */
  cells: readonly DotStripCell[];
  word?: ReactNode;
  continuation?: ReactNode;
  /** Complete sentence shown when there is no room for the cells. */
  words?: ReactNode;
  ends?: readonly [start: string, end: string];
  legend?: readonly DotStripLegendItem[];
  variant?: "auto" | "cells" | "words";
};

export function DotStripGlyph({
  appearance,
}: {
  appearance: DotStripAppearance;
}) {
  const icon = glyphs[appearance];
  return (
    <span
      className={styles.glyph}
      data-appearance={appearance}
      aria-hidden="true"
    >
      {icon && <Icon icon={icon} className={styles.icon} />}
    </span>
  );
}

/** Pairs a summary with individually inspectable cells when they fit. */
export function DotStrip({
  name,
  cells,
  word,
  continuation,
  words,
  ends,
  legend,
  variant = "auto",
  className,
  render,
  ...props
}: DotStripProps) {
  const t = useTranslations();
  const [host, setHost] = useState<HTMLDivElement | null>(null);
  const wordRef = useRef<HTMLParagraphElement>(null);
  const [fits, setFits] = useState(false);
  const compact = cells.length > 13;
  const showCells =
    (variant === "cells" || (variant === "auto" && fits)) && cells.length > 0;
  const showWord =
    word != null || continuation != null || (!showCells && words != null);

  useLayoutEffect(() => {
    if (!host || variant !== "auto") return;
    const measure = () => {
      const pitch = Number.parseFloat(
        getComputedStyle(host).getPropertyValue("--cell-pitch"),
      );
      const nextFits =
        cells.length > 0 && host.clientWidth >= cells.length * pitch;
      if (
        !nextFits &&
        host.contains(host.ownerDocument.activeElement) &&
        host.ownerDocument.activeElement?.hasAttribute("data-figure-mark")
      ) {
        wordRef.current?.focus({ preventScroll: true });
      }
      setFits(nextFits);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(host);
    measure();
    return () => {
      observer.disconnect();
    };
  }, [cells.length, host, variant]);

  return renderElement(
    "div",
    mergeProps(
      {
        ref: variant === "auto" ? setHost : undefined,
        className: partClassName(styles.root, className),
        "data-variant": showCells ? "cells" : "words",
        "data-size": compact ? "compact" : "regular",
        children: (
          <>
            {showWord && (
              <p className={styles.word} ref={wordRef} tabIndex={-1}>
                {!showCells && words != null ? (
                  words
                ) : (
                  <>
                    {word != null && <strong>{word}</strong>}
                    {word != null && continuation != null && " · "}
                    {continuation}
                  </>
                )}
              </p>
            )}
            {showCells && (
              <div className={styles.strip} dir="ltr">
                <FigureMarks
                  name={name}
                  initialMark={cells.at(-1)?.id}
                  className={styles.cells}
                >
                  {cells.map(
                    ({
                      id,
                      label,
                      status,
                      note,
                      current,
                      appearance,
                      indicator,
                    }) => (
                      <FigureMark
                        key={id}
                        value={id}
                        label={note ? `${label} · ${note}` : label}
                        detail={status}
                        aria-current={current ? "true" : undefined}
                        className={styles.cell}
                      >
                        <span
                          className={styles.anchor}
                          data-figure-anchor=""
                          aria-hidden="true"
                        >
                          {indicator ?? (
                            <DotStripGlyph appearance={appearance ?? "empty"} />
                          )}
                        </span>
                      </FigureMark>
                    ),
                  )}
                </FigureMarks>
                {ends && (
                  <div className={styles.ends} aria-hidden="true">
                    <span>{ends[0]}</span>
                    <span>{ends[1]}</span>
                  </div>
                )}
              </div>
            )}
            {showCells && legend && legend.length > 0 && (
              <ul
                className={styles.legend}
                aria-label={t("ui.compositions.dotStrip.legend")}
                role="list"
              >
                {legend.map(({ id, label, appearance }) => (
                  <li key={id}>
                    <DotStripGlyph appearance={appearance} />
                    {label}
                  </li>
                ))}
              </ul>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

/** Supplies the matching Figure table with the most recent cell first. */
export function dotStripTable(
  t: Translate,
  cells: readonly DotStripCell[],
  {
    column = t("ui.compositions.dotStrip.weekColumn"),
    caption = t("ui.compositions.dotStrip.caption"),
  }: { column?: string; caption?: string } = {},
): FigureTableData {
  return {
    caption,
    columns: [
      { id: "label", label: column },
      { id: "status", label: t("ui.compositions.dotStrip.stateColumn") },
    ],
    rows: [...cells].reverse().map(({ id, label, status, note }) => ({
      id,
      cells: { label, status: note ? `${status} · ${note}` : status },
    })),
  };
}
