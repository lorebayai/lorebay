import { BookOpen } from "lucide-react";
import { Fragment, type CSSProperties, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { isolateValues } from "../../primitives/ltr-value";
import styles from "./markdown-view.module.css";
import { linkDestinationEnd } from "./link-destination";
import { parseMarkdown, type MarkdownBlock } from "./parse-markdown";

export interface MarkdownEntryLink {
  /** The Knowledge entry's site-relative path. */
  href: string;
  /** The entry name with its folder path, for the link tooltip. */
  title: string;
}

type Entries = Readonly<Record<string, MarkdownEntryLink>>;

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

/** A bare web address, without the punctuation that ends its sentence. */
const address = /https?:\/\/(?:[^\s<>()]|\([^\s<>()]*\))+/.source;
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
): ReactNode[] {
  const nodes: ReactNode[] = [];
  const marks = new RegExp(
    `${/`([^`]+)`|\*\*(.+?)\*\*|(!?)\[([^\[\]]+)\]\(|\*([^*\s](?:[^*]*[^*\s])?)\*|(?<!\w)_([^_\s](?:[^_]*[^_\s])?)_(?!\w)/.source}|(${address})`,
    "g",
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
          {code}
        </code>
      );
    } else if (strong !== undefined) {
      node = (
        <strong key={index}>{renderMarkdownInline(strong, entries)}</strong>
      );
    } else if (label !== undefined) {
      const delimiter = findLinkEnd(end, !image);
      if (delimiter < 0) {
        marks.lastIndex = index + 1;
        continue;
      }
      const href = text.slice(end, delimiter);
      end = delimiter + 1;
      marks.lastIndex = end;
      node = image ? (
        text.slice(index, end)
      ) : (
        <Fragment key={index}>{link(label, href, entries)}</Fragment>
      );
    } else if (bare !== undefined) {
      // Trimmed one by one: a `+$` pattern takes quadratic time on a long run.
      let length = bare.length;
      while (punctuation.test(bare.charAt(length - 1))) length--;
      const url = bare.slice(0, length);
      end = index + url.length;
      marks.lastIndex = end;
      node = <Fragment key={index}>{link(url, url, entries)}</Fragment>;
    } else if (emphasis !== undefined) {
      node = <em key={index}>{renderMarkdownInline(emphasis, entries)}</em>;
    }
    nodes.push(
      ...isolateValues(text.slice(offset, index), String(offset)),
      node,
    );
    offset = end;
  }

  nodes.push(...isolateValues(text.slice(offset), String(offset)));
  return nodes;
}

function Table({
  columns,
  rows,
  entries,
}: Extract<MarkdownBlock, { kind: "table" }> & {
  entries: Entries | undefined;
}) {
  const t = useTranslations();
  return (
    <div
      className={styles.tableScroll}
      tabIndex={0}
      role="region"
      aria-label={t("ui.patterns.markdownView.tableScroll")}
    >
      <table>
        <thead>
          <tr>
            {columns.map((column, index) => (
              <th scope="col" key={`${String(index)}:${column}`}>
                <bdi>{renderMarkdownInline(column, entries)}</bdi>
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map(({ line, cells }) => (
            <tr key={line}>
              {cells.map((cell, index) => (
                <td key={`${String(index)}:${cell}`}>
                  <bdi>{renderMarkdownInline(cell, entries)}</bdi>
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
  preserveListStart?: boolean;
};

export function headingRank(level: number, depth: number, topDepth: number) {
  return Math.max(level, level + depth - topDepth);
}

export function MarkdownBody({
  markdown,
  headingLevel,
  topDepth = 0,
  entries,
  preserveListStart = false,
}: MarkdownBodyProps) {
  const t = useTranslations();
  const blocks = parseMarkdown(markdown);
  const top =
    topDepth === "first"
      ? (blocks.find((block) => block.kind === "heading")?.depth ?? 0)
      : topDepth;
  return blocks.map((block) => {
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
            {renderMarkdownInline(block.text, entries)}
          </Heading>
        );
      }
      case "paragraph":
        return (
          <p key={block.line} dir="auto">
            {renderMarkdownInline(block.text, entries)}
          </p>
        );
      case "quote":
        return (
          <blockquote key={block.line} dir="auto">
            <p>{renderMarkdownInline(block.text, entries)}</p>
          </blockquote>
        );
      case "code":
        return (
          <pre
            role="region"
            aria-label={t("ui.patterns.markdownView.codeBlock")}
            tabIndex={0}
            key={block.line}
            dir="ltr"
          >
            <code>{block.text}</code>
          </pre>
        );
      case "bullet-list":
      case "ordered-list": {
        const List = block.kind === "bullet-list" ? "ul" : "ol";
        const start =
          preserveListStart && block.kind === "ordered-list"
            ? block.start
            : undefined;
        return (
          <List
            role="list"
            key={block.line}
            dir="auto"
            start={start}
            style={
              start === undefined
                ? undefined
                : ({ "--markdown-list-offset": start - 1 } as CSSProperties)
            }
          >
            {block.items.map(({ line, text }) => (
              <li key={line}>{renderMarkdownInline(text, entries)}</li>
            ))}
          </List>
        );
      }
      case "table":
        return <Table key={block.line} {...block} entries={entries} />;
    }
  });
}
