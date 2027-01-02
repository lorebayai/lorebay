"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useId, useState, type ReactNode } from "react";
import { Link } from "../../../primitives/link";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import { AgentMark, type AgentMarkProps } from "../agent-mark";
import styles from "./agent-quote.module.css";

type QuoteAgent = Pick<
  AgentMarkProps,
  "name" | "letter" | "tone" | "harness" | "badge"
>;

type QuoteFrameProps = Omit<PartProps<"figure">, "children">;

export type CompactQuoteProps = QuoteFrameProps & {
  agent: QuoteAgent;
  text?: string;
  label?: string;
  variant?: "block" | "inline" | "reason";
  defaultExpanded?: boolean;
};

type DisplayQuoteProps = QuoteFrameProps & {
  variant: "display";
  /** The quoted words without surrounding quotation marks. */
  text: string;
  agent?: QuoteAgent;
  attribution?: ReactNode;
};

export type AgentQuoteProps = CompactQuoteProps | DisplayQuoteProps;

function DisplayQuote({
  variant,
  text,
  agent,
  attribution,
  className,
  render,
  ...props
}: DisplayQuoteProps) {
  return renderElement(
    "figure",
    mergeProps(
      {
        className: partClassName(styles.display, className),
        "data-variant": variant,
        children: (
          <>
            <blockquote dir="auto" data-prose="">
              <p>{text}</p>
            </blockquote>
            {(agent || attribution != null) && (
              <figcaption>
                {agent && (
                  <AgentMark
                    {...agent}
                    badge={
                      agent.harness ? (agent.badge ?? "corner") : agent.badge
                    }
                    variant="inline"
                  />
                )}
                {attribution}
              </figcaption>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export function AgentQuote(props: AgentQuoteProps) {
  return props.variant === "display" ? (
    <DisplayQuote {...props} />
  ) : (
    <CompactQuote {...props} />
  );
}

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
  const t = useTranslations();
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
        {expanded
          ? t("ui.shared.agentQuote.less")
          : t("ui.shared.agentQuote.more")}
      </Link>
    </>
  );
}

function CompactQuote({
  agent,
  text = "",
  label,
  variant = "block",
  defaultExpanded = false,
  className,
  render,
  ...props
}: CompactQuoteProps) {
  const t = useTranslations();
  const hasWords = text.trim().length > 0;
  const full = `“${text}”`;
  const preview = hasWords
    ? quotePreview(text, variant === "reason" ? 90 : 80)
    : undefined;
  const mark = (
    <AgentMark
      {...agent}
      badge={agent.harness ? (agent.badge ?? "corner") : agent.badge}
      variant="inline"
    />
  );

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
              {hasWords
                ? t.rich("ui.shared.agentQuote.inlineSays", {
                    mark: () => mark,
                    label: (chunks) => (
                      <span className={styles.label}>{chunks}</span>
                    ),
                    quote: () =>
                      preview ? (
                        <InlineDisclosure
                          preview={preview}
                          full={full}
                          defaultExpanded={defaultExpanded}
                        />
                      ) : (
                        <span dir="auto">{full}</span>
                      ),
                  })
                : t.rich("ui.shared.agentQuote.inlineNoNote", {
                    mark: () => mark,
                  })}
            </p>
          ) : (
            <>
              <figcaption className={styles.caption}>
                {mark}
                {label && <span className={styles.label}>{label}</span>}
              </figcaption>
              {hasWords ? (
                <blockquote className={styles.words} data-prose="">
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
                          {t("ui.shared.agentQuote.more")}
                        </span>
                        <span className={styles.expanded}>{full}</span>{" "}
                        <span
                          className={cx(styles.toggleText, styles.expanded)}
                        >
                          {t("ui.shared.agentQuote.less")}
                        </span>
                      </summary>
                    </details>
                  ) : (
                    <p dir="auto">{full}</p>
                  )}
                </blockquote>
              ) : (
                <p className={styles.words}>
                  {t.rich("ui.shared.agentQuote.noNote", {
                    name: agent.name,
                    v: (value) => <bdi>{value}</bdi>,
                  })}
                </p>
              )}
            </>
          ),
      },
      props,
    ),
    render,
  );
}
