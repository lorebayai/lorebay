"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronDown } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { partClassName } from "../../styles/part-class-name";
import {
  MarkdownBody,
  type MarkdownBodyProps,
  type MarkdownEntryLink,
} from "./markdown-body";
import styles from "./markdown-view.module.css";

const foldedLines = 12;

export type MarkdownViewProps = Omit<PartProps<"div">, "children"> & {
  /** Supports three heading levels, paragraphs, emphasis, lists, pipe tables, quotes, code and links. */
  markdown: string;
  /** Card folds after twelve lines. Compact uses the same type without folding. */
  variant?: "reading" | "compact" | "card" | "review";
  /** Heading level used for the first Markdown heading depth. */
  headingLevel?: 1 | 2 | 3 | 4;
  /** `"first"` gives `headingLevel` to the text's first heading, at whatever depth it starts. */
  topDepth?: MarkdownBodyProps["topDepth"];
  /** Key links by lowercase reference for case-insensitive `entry:` matching. */
  entries?: Readonly<Record<string, MarkdownEntryLink>>;
};

export function MarkdownView({
  markdown,
  variant = "reading",
  headingLevel = 2,
  topDepth,
  entries,
  render,
  className,
  ...props
}: MarkdownViewProps) {
  const t = useTranslations();
  const id = useId();
  const bodyRef = useRef<HTMLDivElement>(null);
  const [disclosure, setDisclosure] = useState<"initial" | "open" | "closed">(
    "initial",
  );
  const [foldSize, setFoldSize] = useState<{ full: number; preview: number }>();
  const overflows = foldSize !== undefined && foldSize.full > foldSize.preview;
  const expanded = disclosure === "open";
  const isCard = variant === "card";

  useLayoutEffect(() => {
    const body = bodyRef.current;
    if (!body) return;

    const blocks = Array.from(body.children) as HTMLElement[];
    const targets = body.querySelectorAll<HTMLElement>("a[href], [tabindex]");

    const syncFold = () => {
      const bounds = body.getBoundingClientRect();
      const full = body.offsetHeight;
      const lineHeight = Number.parseFloat(getComputedStyle(body).lineHeight);
      const preview = Number.isFinite(lineHeight)
        ? Math.min(full, lineHeight * foldedLines)
        : full;
      const cutoff = bounds.top + (full ? preview * (bounds.height / full) : 0);
      const collapsed = full > preview && !expanded;
      setFoldSize((size) =>
        size?.full === full && size.preview === preview
          ? size
          : { full, preview },
      );

      for (const block of blocks) {
        block.inert = collapsed && block.getBoundingClientRect().top >= cutoff;
      }
      // Clipped links need inert to keep keyboard focus on visible content.
      targets.forEach((target) => {
        target.inert =
          collapsed && target.getBoundingClientRect().bottom > cutoff;
      });
    };

    syncFold();
    const observer = new ResizeObserver(syncFold);
    observer.observe(body);
    return () => {
      observer.disconnect();
      blocks.forEach((block) => {
        block.inert = false;
      });
      targets.forEach((target) => {
        target.inert = false;
      });
    };
  }, [entries, expanded, headingLevel, isCard, markdown, topDepth]);

  const body = (
    <MarkdownBody
      markdown={markdown}
      headingLevel={headingLevel}
      topDepth={topDepth}
      entries={entries}
      preserveListStart
      review={variant === "review"}
      discloseAddresses={variant === "review"}
    />
  );
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.view, className),
        "data-variant": variant,
        "data-prose": "",
        children: isCard ? (
          <>
            <div
              id={id}
              className={styles.fold}
              style={
                foldSize
                  ? { blockSize: expanded ? foldSize.full : foldSize.preview }
                  : { maxBlockSize: `${String(foldedLines)}lh` }
              }
              data-animate={disclosure !== "initial" ? "" : undefined}
              data-faded={!expanded && overflows ? "" : undefined}
            >
              <div ref={bodyRef} className={styles.body}>
                {body}
              </div>
            </div>
            {overflows && (
              <Button
                className={styles.disclosure}
                variant="ghost"
                size="sm"
                type="button"
                aria-controls={id}
                aria-expanded={expanded}
                onClick={() => {
                  setDisclosure((state) =>
                    state === "open" ? "closed" : "open",
                  );
                }}
              >
                <span className={styles.disclosureLabel}>
                  {expanded
                    ? t("ui.patterns.markdownView.showLess")
                    : t("ui.patterns.markdownView.showAll")}
                  <Icon icon={ChevronDown} className={styles.disclosureIcon} />
                </span>
              </Button>
            )}
          </>
        ) : (
          <div className={styles.body}>{body}</div>
        ),
      },
      props,
    ),
    render,
  );
}
