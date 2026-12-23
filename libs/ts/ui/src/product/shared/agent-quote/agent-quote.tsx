"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useId, useState } from "react";
import { Link } from "../../../primitives/link";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import { AgentMark, type AgentMarkProps } from "../agent-mark";
import styles from "./agent-quote.module.css";

export type AgentQuoteProps = Omit<PartProps<"figure">, "children"> & {
  agent: Pick<AgentMarkProps, "name" | "letter" | "tone">;
  text?: string;
  label?: string;
  variant?: "block" | "inline" | "reason";
  defaultExpanded?: boolean;
};

const quoteSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

function quotePreview(text: string, previewLength: number): string | undefined {
  if (text.length <= previewLength) return undefined;

  let length = 0;
  for (const { index } of quoteSegmenter.segment(text)) {
    if (length === previewLength) {
      return `“${text.slice(0, index).trimEnd()}…`;
    }
    length += 1;
  }
  return undefined;
}

function InlineDisclosure({
  preview,
  full,
  defaultExpanded,
}: {
  preview: string;
  full: string;
  defaultExpanded: boolean;
}) {
  const [expanded, setExpanded] = useState(defaultExpanded);
  const textId = useId();

  return (
    <>
      <span id={textId} dir="auto">
        {expanded ? full : preview}
      </span>{" "}
      <Link
        className={styles.inlineToggle}
        aria-expanded={expanded}
        aria-controls={textId}
        render={
          <button
            type="button"
            onClick={() => {
              setExpanded((open) => !open);
            }}
          />
        }
      >
        {expanded ? "less" : "more"}
      </Link>
    </>
  );
}

export function AgentQuote({
  agent,
  text = "",
  label,
  variant = "block",
  defaultExpanded = false,
  className,
  render,
  ...props
}: AgentQuoteProps) {
  const hasWords = text.trim().length > 0;
  const full = `“${text}”`;
  const preview = hasWords
    ? quotePreview(text, variant === "reason" ? 90 : 80)
    : undefined;
  const mark = <AgentMark {...agent} variant="inline" />;

  return renderElement(
    "figure",
    mergeProps(
      {
        className: partClassName(styles.quote, className),
        "data-variant": variant,
        "data-tone": agent.tone ?? "tint-1",
        children:
          variant === "inline" ? (
            <p className={styles.words}>
              {mark}{" "}
              {hasWords ? (
                <>
                  <span className={styles.label}>says</span>{" "}
                  {preview ? (
                    <InlineDisclosure
                      preview={preview}
                      full={full}
                      defaultExpanded={defaultExpanded}
                    />
                  ) : (
                    <span dir="auto">{full}</span>
                  )}
                </>
              ) : (
                "left no note."
              )}
            </p>
          ) : (
            <>
              <figcaption className={styles.caption}>
                {mark}
                {label && <span className={styles.label}>{label}</span>}
              </figcaption>
              {hasWords ? (
                <blockquote className={styles.words}>
                  {preview ? (
                    <details
                      className={styles.disclosure}
                      open={defaultExpanded}
                    >
                      <summary dir="auto">
                        <span className={styles.collapsed}>{preview}</span>{" "}
                        <span
                          className={cx(styles.toggleText, styles.collapsed)}
                        >
                          more
                        </span>
                        <span className={styles.expanded}>{full}</span>{" "}
                        <span
                          className={cx(styles.toggleText, styles.expanded)}
                        >
                          less
                        </span>
                      </summary>
                    </details>
                  ) : (
                    <p dir="auto" data-prose="">
                      {full}
                    </p>
                  )}
                </blockquote>
              ) : (
                <p className={styles.words}>{agent.name} left no note.</p>
              )}
            </>
          ),
      },
      props,
    ),
    render,
  );
}
