"use client";

import { Fragment, useContext } from "react";
import { useTranslations } from "#translator";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import { diffLines, markedLineDiff, type LineRow } from "./diff";
import type { DifferenceLine } from "./difference";
import { DiffCells } from "./diff-context";
import { DiffMark } from "./diff-body";
import { reviewText } from "../markdown-view/review-text";
import styles from "./diff-view.module.css";

type TextPair = {
  before: string;
  after: string;
};

export type PlainTextDiffProps = (
  TextPair | { marked: readonly DifferenceLine[]; dir: "ltr" | "auto" }
) & {
  className?: string;
  side: "before" | "after";
};

type ChangedSpans = Extract<LineRow, { kind: "changed" }>["spans"];

function renderChangedLine(
  spans: ChangedSpans,
  beforeSide: boolean,
  blankLineLabel: string,
) {
  const mark = beforeSide ? "removal" : "addition";
  const hasVisibleText = spans.some((span) =>
    "same" in span
      ? span.same.trim().length > 0
      : beforeSide
        ? span.removed.trim().length > 0
        : span.added.trim().length > 0,
  );
  if (!hasVisibleText) {
    return (
      <DiffMark kind={mark}>
        <VisuallyHidden>{blankLineLabel}</VisuallyHidden>
      </DiffMark>
    );
  }
  return spans.map((span, spanIndex) => (
    <Fragment key={spanIndex}>
      {"same" in span ? (
        span.same
      ) : beforeSide ? (
        span.removed ? (
          <DiffMark kind="removal">{span.removed}</DiffMark>
        ) : null
      ) : span.added ? (
        <DiffMark kind="addition">{span.added}</DiffMark>
      ) : null}
    </Fragment>
  ));
}

/** Shows one side of a plain-text comparison whole, with changed lines marked. */
export function PlainTextDiff(props: PlainTextDiffProps) {
  const t = useTranslations();
  const diffCells = useContext(DiffCells);
  const blankLineLabel = t("ui.diffView.diffView.blankLine");
  const marked = "marked" in props;
  const rows = marked
    ? markedLineDiff(
        props.marked.map(({ mark, text }) => ({
          mark,
          text: reviewText(text, false, true).replaceAll("\t", "[U+0009]"),
        })),
        diffCells,
      )
    : diffLines(props.before, props.after, diffCells);
  const beforeSide = props.side === "before";
  const dir = marked ? props.dir : "auto";

  return (
    <span
      className={cx(styles.inline, styles.plainText, props.className)}
      data-prose=""
    >
      {rows.map((row, index) => {
        if (beforeSide && row.kind === "added") return null;
        if (!beforeSide && row.kind === "removed") return null;
        if (row.kind === "unchanged") {
          return (
            <span key={index} className={styles.plainLine} dir={dir}>
              {marked && "  "}
              {row.text}
            </span>
          );
        }

        const change = beforeSide ? "removed" : "added";
        const content =
          row.kind === "changed" ? (
            renderChangedLine(row.spans, beforeSide, blankLineLabel)
          ) : (
            <DiffMark kind={row.kind === "removed" ? "removal" : "addition"}>
              {row.text.trim() ? (
                row.text
              ) : (
                <>
                  {row.text}
                  <VisuallyHidden>{blankLineLabel}</VisuallyHidden>
                </>
              )}
            </DiffMark>
          );

        return (
          <span
            key={index}
            className={cx(styles.plainLine, styles.redline)}
            data-change={change}
            dir={dir}
          >
            {marked && (beforeSide ? "- " : "+ ")}
            {content}
          </span>
        );
      })}
    </span>
  );
}
