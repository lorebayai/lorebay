import { BookOpen } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { isolateValues } from "../../primitives/ltr-value";
import styles from "./markdown-view.module.css";
import { bareAddress, linkDestinationEnd } from "./link-destination";
import {
  losesMarkdownSpacing,
  parseMarkdown,
  type MarkdownBlock,
} from "./parse-markdown";
import {
  drawsNothing,
  hasFenceMetadata,
  reviewAddress,
  reviewProse,
  reviewSource,
  reviewText,
  sourceSyntax,
} from "./review-text";

export interface MarkdownEntryLink {
  /** The Knowledge entry's site-relative path. */
  href: string;
  /** The entry name with its folder path, for the link tooltip. */
  title: string;
}

type Entries = Readonly<Record<string, MarkdownEntryLink>>;
const maxReviewColumns = 8;

export function resolveMarkdownEntryLink(
  entries: Entries | undefined,
  reference: string,
) {
  if (!entries) return;
  const lookup = (value: string) => {
    const key = Object.hasOwn(entries, value) ? value : value.toLowerCase();
    return Object.hasOwn(entries, key) ? entries[key] : undefined;
  };
  let entry = lookup(reference);
  if (!entry && reference.includes("%")) {
    try {
      entry = lookup(decodeURIComponent(reference));
    } catch {
      return undefined;
    }
  }
  if (
    !entry?.href.startsWith("/") ||
    /^\/[/\\]|[\u0000-\u0020\u007f]/u.test(entry.href)
  ) {
    return undefined;
  }
  return entry;
}

function externalHref(href: string): string | undefined {
  if (!/^https?:\/\//i.test(href)) return undefined;
  try {
    const url = new URL(href);
    return url.hostname ? url.href : undefined;
  } catch {
    return undefined;
  }
}

const punctuation = /[.,;:!?'"\]}。，、；：！？）」』】]/u;

function BrokenLinkLabel() {
  const t = useTranslations();
  return (
    <small className={styles.brokenLabel}>
      {t("ui.patterns.markdownView.linkBroken")}
    </small>
  );
}

function NewTabNotice() {
  const t = useTranslations();
  return (
    <VisuallyHidden>
      {" "}
      {t("ui.patterns.markdownView.opensInNewTab")}
    </VisuallyHidden>
  );
}

function link(text: string, target: string, entries: Entries | undefined) {
  if (target.startsWith("entry:")) {
    const entry = resolveMarkdownEntryLink(
      entries,
      target.slice("entry:".length),
    );
    if (!entry) {
      return (
        <>
          <s className={styles.broken}>{text}</s>
          <BrokenLinkLabel />
        </>
      );
    }

    return (
      <a className={styles.entry} href={entry.href} title={entry.title}>
        <Icon icon={BookOpen} className={styles.entryIcon} />
        <span>{text}</span>
      </a>
    );
  }

  const href = externalHref(target);
  return href ? (
    <a
      className={styles.external}
      href={href}
      target="_blank"
      rel="noopener noreferrer"
    >
      {text}
      <NewTabNotice />
    </a>
  ) : (
    text
  );
}

export function renderMarkdownInline(
  text: string,
  entries: Entries | undefined,
  options?: {
    review?: boolean;
    /** Shows every unseen character as its code, for a change that would not show otherwise. */
    reveal?: boolean;
    showAddress?: (address: string) => ReactNode;
    labelOnly?: boolean;
  },
): ReactNode[] {
  const { review, reveal, showAddress, labelOnly } = options ?? {};
  const words = (text: string) =>
    !review ? text : reveal ? reviewText(text) : reviewProse(text);
  const nodes: ReactNode[] = [];
  const marks = new RegExp(
    `${/`([^`]+)`|\*\*(.+?)\*\*|(!?)\[([^\[\]]*)\]\(|\*([^*\s](?:[^*]*[^*\s])?)\*|(?<!\w)_([^_\s](?:[^_]*[^_\s])?)_(?!\w)/.source}|(${bareAddress})`,
    "gi",
  );
  const findLinkEnd = linkDestinationEnd(text);
  let offset = 0;

  for (let match = marks.exec(text); match; match = marks.exec(text)) {
    const { index } = match;
    const [
      source,
      code,
      strong,
      image,
      label,
      starEmphasis,
      underscoreEmphasis,
      bare,
    ] = match;
    const emphasis = starEmphasis ?? underscoreEmphasis;
    let end = marks.lastIndex;
    let node: ReactNode = source;

    if (code !== undefined) {
      node = (
        <code key={index} dir="ltr">
          {review ? reviewText(code) : code}
        </code>
      );
    } else if (strong !== undefined) {
      node = (
        <strong key={index}>
          {renderMarkdownInline(strong, entries, options)}
        </strong>
      );
    } else if (label !== undefined) {
      const delimiter = findLinkEnd(end, !image);
      if (delimiter < 0 || (!label && !showAddress && !labelOnly)) {
        marks.lastIndex = index + 1;
        continue;
      }
      const href = text.slice(end, delimiter);
      end = delimiter + 1;
      marks.lastIndex = end;
      node = (
        <Fragment key={index}>
          {labelOnly
            ? words(label)
            : image
              ? showAddress
                ? words(label)
                : words(text.slice(index, end))
              : link(words(label), href, entries)}
          {showAddress?.(href)}
        </Fragment>
      );
    } else if (bare !== undefined) {
      // Trimmed one by one: a `+$` pattern takes quadratic time on a long run.
      let length = bare.length;
      while (punctuation.test(bare.charAt(length - 1))) length--;
      const url = bare.slice(0, length);
      end = index + url.length;
      marks.lastIndex = end;
      node = (
        <Fragment key={index}>
          {showAddress
            ? showAddress(url)
            : labelOnly
              ? words(url)
              : link(words(url), url, entries)}
        </Fragment>
      );
    } else if (emphasis !== undefined) {
      node = (
        <em key={index}>{renderMarkdownInline(emphasis, entries, options)}</em>
      );
    }
    nodes.push(
      ...isolateValues(
        words(text.slice(offset, index)),
        String(offset),
        review,
      ),
      node,
    );
    offset = end;
  }

  nodes.push(
    ...isolateValues(words(text.slice(offset)), String(offset), review),
  );
  return nodes;
}

export function MarkdownTable({
  columns,
  rows,
  entries,
  review,
  keepHeader,
  renderCell = (text) => renderMarkdownInline(text, entries, { review }),
}: Extract<MarkdownBlock, { kind: "table" }> & {
  entries: Entries | undefined;
  review?: boolean;
  /** Keeps the header over stacked rows when their labels can't stand in for it. */
  keepHeader?: boolean;
  renderCell?: (text: string, column: number, row?: number) => ReactNode;
}) {
  const t = useTranslations();
  // A stacked cell's label drops a heading's link, and a column no row reaches gets no label.
  const repeated =
    rows.some(({ cells }) => cells.length >= columns.length) &&
    !columns.some((column) => /\]\(|https?:\/\//i.test(column));
  return (
    <div
      className={styles.tableScroll}
      data-review={
        review
          ? columns.length > maxReviewColumns ||
            rows.some(({ cells }) => cells.length > maxReviewColumns)
            ? "stacked"
            : "columns"
          : undefined
      }
      data-header={keepHeader || !repeated ? "kept" : undefined}
      tabIndex={review ? undefined : 0}
      role={review ? undefined : "region"}
      aria-label={
        review ? undefined : t("ui.patterns.markdownView.tableScroll")
      }
    >
      <table role={review ? "table" : undefined}>
        <thead>
          <tr role={review ? "row" : undefined}>
            {columns.map((column, index) => (
              <th
                scope="col"
                role={review ? "columnheader" : undefined}
                key={`${String(index)}:${column}`}
              >
                <bdi>{renderCell(column, index)}</bdi>
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map(({ line, cells }, row) => (
            <tr key={line} role={review ? "row" : undefined}>
              {cells.map((cell, index) => (
                <td
                  role={review ? "cell" : undefined}
                  key={`${String(index)}:${cell}`}
                >
                  {review && columns[index] && (
                    <bdi className={styles.cellLabel} aria-hidden="true">
                      {renderMarkdownInline(columns[index], entries, {
                        review,
                        labelOnly: true,
                      })}
                      {": "}
                    </bdi>
                  )}
                  <bdi>{renderCell(cell, index, row)}</bdi>
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

const headings = ["h1", "h2", "h3", "h4", "h5", "h6"] as const;

export type MarkdownBodyProps = {
  markdown: string;
  headingLevel: 1 | 2 | 3 | 4;
  /** The Markdown depth that takes `headingLevel`, or `"first"` for the first heading's; shallower headings take it too. */
  topDepth?: number | "first";
  entries: Entries | undefined;
  review?: boolean;
  reveal?: boolean;
  discloseAddresses?: boolean;
};

export function headingRank(level: number, depth: number, topDepth: number) {
  return Math.max(level, level + depth - topDepth);
}

export function MarkdownBody({
  markdown,
  headingLevel,
  topDepth = 0,
  entries,
  review,
  reveal,
  discloseAddresses,
}: MarkdownBodyProps) {
  const t = useTranslations();
  const blocks = parseMarkdown(markdown);
  const lines =
    discloseAddresses || reveal
      ? markdown.replace(/\r\n?/gu, "\n").split("\n")
      : undefined;
  const render = (text: string) =>
    discloseAddresses && drawsNothing(text)
      ? reviewText(text)
      : renderMarkdownInline(text, entries, {
          review,
          reveal,
          showAddress: discloseAddresses ? reviewAddress : undefined,
        });
  const top =
    topDepth === "first"
      ? (blocks.find((block) => block.kind === "heading")?.depth ?? 0)
      : topDepth;
  if (reveal && blocks.length === 0 && losesMarkdownSpacing(markdown, blocks))
    return (
      <pre className={styles.wrapCode} dir="ltr">
        <code>{reviewSource(markdown)}</code>
      </pre>
    );
  return blocks.map((block, index) => {
    if (lines) {
      const source = lines
        .slice(reveal && index === 0 ? 0 : block.line, blocks[index + 1]?.line)
        .join("\n")
        .replace(reveal ? /[ \t\n]+$/u : /\s+$/u, "");
      if (
        (reveal && losesMarkdownSpacing(source, [block])) ||
        (discloseAddresses &&
          (sourceSyntax.test(source) ||
            (block.kind === "code" && hasFenceMetadata(source))))
      ) {
        return (
          <pre className={styles.wrapCode} dir="ltr" key={block.line}>
            <code>{reviewSource(source)}</code>
          </pre>
        );
      }
    }
    switch (block.kind) {
      case "heading": {
        const Heading =
          headings[headingRank(headingLevel, block.depth, top) - 1] ?? "h6";
        return (
          <Heading
            className={styles.heading}
            data-depth={block.depth}
            dir="auto"
            key={block.line}
          >
            {render(block.text)}
          </Heading>
        );
      }
      case "paragraph":
        return (
          <p key={block.line} dir="auto">
            {render(block.text)}
          </p>
        );
      case "quote":
        return (
          <blockquote key={block.line} dir="auto">
            <p>{render(block.text)}</p>
          </blockquote>
        );
      case "code":
        return (
          <pre
            className={review ? styles.wrapCode : undefined}
            role="region"
            aria-label={t("ui.patterns.markdownView.codeBlock")}
            tabIndex={review ? undefined : 0}
            key={block.line}
            dir="ltr"
          >
            <code>{review ? reviewText(block.text) : block.text}</code>
          </pre>
        );
      case "bullet-list":
      case "ordered-list": {
        const List = block.kind === "bullet-list" ? "ul" : "ol";
        return (
          <List
            role="list"
            key={block.line}
            dir="auto"
            start={block.kind === "ordered-list" ? block.start : undefined}
          >
            {block.items.map(({ line, text }) => (
              <li key={line}>{render(text)}</li>
            ))}
          </List>
        );
      }
      case "table":
        return (
          <MarkdownTable
            key={block.line}
            {...block}
            entries={entries}
            review={review}
            renderCell={render}
          />
        );
    }
  });
}
