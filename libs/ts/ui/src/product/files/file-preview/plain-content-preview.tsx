"use client";

import { useTranslations } from "#translator";
import { File, Folder } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { Tabs, TabsList, TabsPanel, TabsTab } from "../../../primitives/tabs";
import styles from "./plain-preview.module.css";

type Span = {
  text: string;
  marks: readonly string[];
  token?: string;
  href?: string;
};
type Block = {
  type: string;
  children: readonly Block[];
  spans: readonly Span[];
  level?: number;
  start?: number;
  src?: string;
  rows?: readonly (readonly (readonly Span[])[])[];
};

export type PreviewCut = {
  shown: number;
  total: number;
  unit: "bytes" | "lines" | "rows";
};

export function CutNotice({ cut }: { cut: PreviewCut }) {
  const t = useTranslations();
  const format = useFormats();
  const counts = {
    shown: format.number(cut.shown),
    total: format.number(cut.total),
  };
  const notice = {
    bytes: t("ui.files.plainPreview.cutBytes", counts),
    lines: t("ui.files.plainPreview.cutLines", counts),
    rows: t("ui.files.plainPreview.cutRows", counts),
  };
  return <p className={styles.previewFact}>{notice[cut.unit]}</p>;
}

function safeLink(input?: string, email = false) {
  const url = input && URL.parse(input);
  if (
    url &&
    (url.protocol === "https:" ||
      url.protocol === "http:" ||
      (email && url.protocol === "mailto:"))
  )
    return url.href;
}

function spanContent({ text, marks, token, href }: Span, showHidden: boolean) {
  const hidden = marks.includes("hidden");
  if (hidden && !showHidden) return null;
  let content: ReactNode = hidden ? sourceCharacters(text) : text;
  if (marks.includes("code")) content = <code>{content}</code>;
  if (marks.includes("strong")) content = <strong>{content}</strong>;
  if (marks.includes("emphasis")) content = <em>{content}</em>;
  if (marks.includes("strike")) content = <s>{content}</s>;
  const address = marks.includes("link") ? safeLink(href, true) : undefined;
  if (address)
    content = (
      <a href={address} target="_blank" rel="noopener noreferrer">
        {content}
      </a>
    );
  if (token) content = <span data-token={token}>{content}</span>;
  return hidden ? (
    <mark className={styles.hiddenSpan} data-hidden="">
      {content}
    </mark>
  ) : (
    content
  );
}

function spans(values: readonly Span[], showHidden: boolean) {
  return values.map((span, index) => (
    <Fragment key={index}>{spanContent(span, showHidden)}</Fragment>
  ));
}

function MarkdownBlock({
  block,
  showHidden,
}: {
  block: Block;
  showHidden: boolean;
}) {
  const content = spans(block.spans, showHidden);
  const children = block.children.map((child, index) => (
    <MarkdownBlock key={index} block={child} showHidden={showHidden} />
  ));
  switch (block.type) {
    case "heading": {
      const headings = ["h2", "h3", "h4", "h5", "h6"] as const;
      const Heading = headings[(block.level ?? 1) - 1] ?? "h6";
      return <Heading>{content}</Heading>;
    }
    case "list":
      return block.start !== undefined ? (
        <ol start={block.start}>{children}</ol>
      ) : (
        <ul>{children}</ul>
      );
    case "item":
      return (
        <li>
          {content}
          {children}
        </li>
      );
    case "quote":
      return (
        <blockquote>
          {content}
          {children}
        </blockquote>
      );
    case "code":
      return (
        <pre>
          <code>{content}</code>
        </pre>
      );
    case "html_as_text":
      return showHidden ||
        block.spans.some(
          ({ marks, text }) => text.trim() && !marks.includes("hidden"),
        ) ? (
        <pre>{content}</pre>
      ) : null;
    case "rule":
      return <hr />;
    case "table": {
      const [header, ...rows] = block.rows ?? [];
      return (
        <div className={styles.tableScroll}>
          <table className={styles.grid}>
            {header && (
              <thead>
                <tr>
                  {header.map((cell, index) => (
                    <th key={index} scope="col">
                      {spans(cell, showHidden)}
                    </th>
                  ))}
                </tr>
              </thead>
            )}
            <tbody>
              {rows.map((row, index) => (
                <tr key={index}>
                  {row.map((cell, column) => (
                    <td key={column}>{spans(cell, showHidden)}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    }
    case "image": {
      const address = safeLink(block.src);
      return (
        <figure className={styles.remoteImage}>
          {block.spans.some(
            ({ text, marks }) =>
              text && (showHidden || !marks.includes("hidden")),
          ) && <figcaption>{content}</figcaption>}
          {address ? (
            <a
              dir="ltr"
              href={address}
              target="_blank"
              rel="noopener noreferrer"
            >
              {block.src}
            </a>
          ) : (
            <bdi>{block.src}</bdi>
          )}
        </figure>
      );
    }
    default:
      return (
        <p>
          {content}
          {children}
        </p>
      );
  }
}

export function MarkdownBlocksPreview({
  blocks,
  showHidden,
}: {
  blocks: readonly Block[];
  showHidden: boolean;
}) {
  return (
    <div className={styles.markdown}>
      {blocks.map((block, index) => (
        <MarkdownBlock key={index} block={block} showHidden={showHidden} />
      ))}
    </div>
  );
}

function NumberedLines({
  lines,
}: {
  lines: readonly { number: number; content: ReactNode }[];
}) {
  const format = useFormats();
  return (
    <div className={styles.lines}>
      {lines.map(({ number, content }) => (
        <div className={styles.line} key={number}>
          <span className={styles.lineNumber} aria-hidden="true">
            {format.number(number)}
          </span>
          <bdi className={styles.lineContent}>{content}</bdi>
        </div>
      ))}
    </div>
  );
}

export function CodeLinesPreview({
  lines,
  showHidden,
}: {
  lines: readonly { number: number; spans: readonly Span[] }[];
  showHidden: boolean;
}) {
  return (
    <NumberedLines
      lines={lines.map((line) => ({
        number: line.number,
        content: spans(line.spans, showHidden),
      }))}
    />
  );
}

function sourceCharacters(line: string) {
  const parts = line.split(
    /([\p{Default_Ignorable_Code_Point}\p{Bidi_Control}\u115f\u1160\u2800\u3164\uffa0\ufff9-\ufffb\u{13430}-\u{1343f}])/u,
  );
  return parts.map((part, index) => {
    const code = index % 2 ? part.codePointAt(0) : undefined;
    if (code === undefined) return part;
    const identity = `U+${code.toString(16).toUpperCase().padStart(4, "0")}`;
    return (
      <bdi className={styles.hiddenSpan} data-hidden="" dir="ltr" key={index}>
        {identity}
      </bdi>
    );
  });
}

export function MarkdownSourceLines({ text }: { text: string }) {
  const lines = text.split(/\r?\n/u);
  if (lines.at(-1) === "") lines.pop();
  return (
    <NumberedLines
      lines={lines.map((line, index) => ({
        number: index + 1,
        content: sourceCharacters(line),
      }))}
    />
  );
}

type Sheet = {
  name: string | null;
  rows_total: number;
  columns_total: number;
  rows: readonly (readonly string[])[];
};

function SheetGrid({ sheet }: { sheet: Sheet }) {
  const t = useTranslations();
  const format = useFormats();
  const columns = Math.max(0, ...sheet.rows.map((row) => row.length));
  const numbers = Array.from({ length: columns }, (_, index) => index + 1);
  return (
    <>
      <p className={styles.previewFact}>
        {t("ui.files.plainPreview.tableSize", {
          rows: sheet.rows_total,
          columns: sheet.columns_total,
        })}
      </p>
      <div
        className={styles.tableScroll}
        role="region"
        aria-label={t("ui.files.plainPreview.grid")}
        tabIndex={0}
      >
        <table className={styles.grid}>
          <thead>
            <tr>
              <th scope="col" className={styles.rowHeading}>
                {t("ui.files.plainPreview.row")}
              </th>
              {numbers.map((number) => (
                <th scope="col" key={number}>
                  {format.number(number)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {sheet.rows.map((row, index) => (
              <tr key={index}>
                <th scope="row">{format.number(index + 1)}</th>
                {numbers.map((column) => (
                  <td key={column}>
                    <bdi>{row[column - 1]}</bdi>
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </>
  );
}

export function TablePreview({ sheets }: { sheets: readonly Sheet[] }) {
  const t = useTranslations();
  if (!sheets[0]) return null;
  if (sheets.length === 1) return <SheetGrid sheet={sheets[0]} />;
  return (
    <Tabs defaultValue="0">
      <TabsList
        className={styles.sheetTabs}
        aria-label={t("ui.files.plainPreview.sheets")}
      >
        {sheets.map((sheet, index) => (
          <TabsTab key={index} value={String(index)}>
            <bdi>
              {sheet.name ||
                t("ui.files.plainPreview.sheet", { number: index + 1 })}
            </bdi>
          </TabsTab>
        ))}
      </TabsList>
      {sheets.map((sheet, index) => (
        <TabsPanel key={index} value={String(index)}>
          <SheetGrid sheet={sheet} />
        </TabsPanel>
      ))}
    </Tabs>
  );
}

export function ArchiveListingPreview({
  entries,
  total,
}: {
  entries: readonly { path: string; size: number; kind: "file" | "folder" }[];
  total: number;
}) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <>
      <p className={styles.previewFact}>
        {t("ui.files.plainPreview.entries", { count: total })}
      </p>
      <div
        className={styles.tableScroll}
        role="region"
        aria-label={t("ui.files.plainPreview.archive")}
        tabIndex={0}
      >
        <table className={styles.grid}>
          <thead>
            <tr>
              <th scope="col">{t("ui.files.plainPreview.path")}</th>
              <th scope="col">{t("ui.files.plainPreview.size")}</th>
            </tr>
          </thead>
          <tbody>
            {entries.map(({ path, size, kind }, index) => (
              <tr key={index}>
                <td className={styles.archivePath}>
                  <span className={styles.archiveEntry}>
                    <Icon
                      icon={kind === "folder" ? Folder : File}
                      label={
                        kind === "folder"
                          ? t("ui.files.plainPreview.folder")
                          : t("ui.files.plainPreview.file")
                      }
                    />
                    <bdi>{path}</bdi>
                  </span>
                </td>
                <td className={styles.archiveSize}>
                  {kind === "file" && format.size(size)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </>
  );
}
