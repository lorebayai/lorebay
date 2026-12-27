import { ChevronRight } from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import {
  headingRank,
  MarkdownBody,
  MarkdownTable,
  renderMarkdownInline,
  type MarkdownEntryLink,
} from "../markdown-view/markdown-body";
import markdown from "../markdown-view/markdown-view.module.css";
import {
  orderedListStart,
  parseMarkdown,
} from "../markdown-view/parse-markdown";
import { blockMarkdown, wholeLink, type DiffRow } from "./diff";
import styles from "./diff-view.module.css";

type Entries = Readonly<Record<string, MarkdownEntryLink>>;
type Unchanged = Extract<DiffRow, { kind: "unchanged" }>;
type Changed = Exclude<DiffRow, Unchanged>;
type Block = Unchanged["blocks"][number];
type Side = "inline" | "before" | "after";

const codePoint = (character: string) =>
  `[U+${(character.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}]`;
const invisible = /[\p{Cc}\p{Cf}\p{Default_Ignorable_Code_Point}\p{Z}]/gu;
const showAddress = (address: string) => (
  <bdi dir="ltr" className={styles.address}>
    {address.replace(invisible, codePoint)}
  </bdi>
);

type BodyProps = {
  rows: readonly DiffRow[];
  entries?: Entries;
  context: "folded" | "full";
  onReveal: (message: string) => void;
  headingLevel: 1 | 2 | 3 | 4;
};

export function DiffMark({
  kind,
  children,
  variant,
}: {
  variant?: "passage";
  kind: "addition" | "removal";
  children: ReactNode;
}) {
  const t = useTranslations();
  const Mark = kind === "addition" ? "ins" : "del";
  return (
    <Mark className={styles[kind]} data-variant={variant}>
      {/* The label must not set the direction of a dir="auto" parent. */}
      <VisuallyHidden dir="auto">
        {" "}
        {kind === "addition"
          ? t("ui.diffView.diffView.addedPrefix")
          : t("ui.diffView.diffView.removedPrefix")}{" "}
      </VisuallyHidden>
      {children}
    </Mark>
  );
}

const headings = ["h1", "h2", "h3", "h4", "h5", "h6"] as const;

function headingDepth(block: Block) {
  return (block.source.match(/^#+/u)?.[0].length ?? 1) - 1;
}

// Bodies often open at `##`; the shallowest shown heading sits right under the title.
function topDepth(blocks: readonly Block[]) {
  const depths = blocks
    .filter((block) => block.kind === "heading")
    .map(headingDepth);
  return depths.length ? Math.min(...depths) : 0;
}

function foldRange(
  row: Unchanged,
  index: number,
  rows: number,
  context: BodyProps["context"],
) {
  const leading = index === 0 ? 0 : 1;
  const end = row.blocks.length - (index === rows - 1 ? 0 : 1);
  return context === "folded" && end - leading >= 2
    ? { leading, end }
    : undefined;
}

function RedlineBlock({
  block,
  kind,
  headingLevel,
  top,
  children,
}: {
  block: Block;
  kind: Changed["kind"];
  headingLevel: BodyProps["headingLevel"];
  top: number;
  children: ReactNode;
}) {
  const t = useTranslations();
  const mark = { className: styles.redline, "data-change": kind };
  switch (block.kind) {
    case "heading": {
      const depth = headingDepth(block);
      const Heading =
        headings[headingRank(headingLevel, depth, top) - 1] ?? "h6";
      return (
        <Heading
          {...mark}
          className={cx(styles.redline, markdown.heading)}
          data-depth={depth}
          dir="auto"
        >
          {children}
        </Heading>
      );
    }
    case "item": {
      const start = orderedListStart(block.source);
      return start !== undefined ? (
        <ol {...mark} start={start} dir="auto">
          <li>{children}</li>
        </ol>
      ) : (
        <ul {...mark} role="list" dir="auto">
          <li>{children}</li>
        </ul>
      );
    }
    case "quote":
      return (
        <blockquote {...mark} dir="auto">
          <p>{children}</p>
        </blockquote>
      );
    case "code":
    case "source":
      return (
        <div {...mark}>
          <pre
            className={markdown.wrapCode}
            role="region"
            aria-label={
              block.kind === "code"
                ? t("ui.diffView.diffView.codeBlock")
                : t("ui.diffView.diffView.markdownSource")
            }
            dir="ltr"
          >
            <code>{children}</code>
          </pre>
        </div>
      );
    default:
      return (
        <p {...mark} dir="auto">
          {children}
        </p>
      );
  }
}

function addressChange(
  removed: string,
  added: string,
  side: Side,
  entries?: Entries,
) {
  const text = side === "before" ? removed : added;
  const [, image, label] = wholeLink.exec(text) ?? [];
  return (
    <>
      {image ? label : renderMarkdownInline(text, entries)}
      {side !== "after" && (
        <DiffMark kind="removal">
          {showAddress(wholeLink.exec(removed)?.[3] ?? removed)}
        </DiffMark>
      )}
      {side !== "before" && (
        <DiffMark kind="addition">
          {showAddress(wholeLink.exec(added)?.[3] ?? added)}
        </DiffMark>
      )}
    </>
  );
}

function Redline({
  row,
  side,
  entries,
  headingLevel,
  top,
}: {
  row: Changed;
  side: Side;
  entries: Entries | undefined;
  headingLevel: BodyProps["headingLevel"];
  top: number;
}) {
  const block =
    row.kind === "changed"
      ? side === "before"
        ? row.before
        : row.after
      : row.block;
  const rich = block.kind !== "code" && block.kind !== "table";
  const render = (text: string, changed = false) => {
    if (block.kind === "source") {
      const blankChange = changed && !text.trim();
      return text.replace(invisible, (character) =>
        /[ \t\n]/u.test(character) && !blankChange
          ? character
          : codePoint(character),
      );
    }
    return rich
      ? renderMarkdownInline(text, entries, changed ? showAddress : undefined)
      : text;
  };
  if (block.kind === "table") {
    const blocks =
      row.kind === "changed" && side === "inline"
        ? [row.before, row.after]
        : [block];
    return blocks.map((value, index) => {
      const table = parseMarkdown(value.source)[0];
      const mark =
        row.kind === "removed" ||
        side === "before" ||
        (blocks.length === 2 && index === 0)
          ? "removal"
          : "addition";
      return (
        <div
          key={index}
          className={styles.redline}
          data-change={mark === "removal" ? "removed" : "added"}
        >
          {table?.kind === "table" ? (
            <MarkdownTable
              {...table}
              entries={entries}
              review
              renderCell={(text) => (
                <DiffMark kind={mark}>
                  {renderMarkdownInline(text, entries, showAddress)}
                </DiffMark>
              )}
            />
          ) : (
            <DiffMark kind={mark}>{value.source}</DiffMark>
          )}
        </div>
      );
    });
  }
  const content =
    row.kind === "changed" ? (
      row.spans.map((span, index) => (
        <Fragment key={index}>
          {"same" in span ? (
            render(span.same)
          ) : span.addressOnly ? (
            addressChange(span.removed, span.added, side, entries)
          ) : (
            <>
              {side !== "after" && span.removed && (
                <DiffMark kind="removal">{render(span.removed, true)}</DiffMark>
              )}
              {side !== "before" && span.added && (
                <DiffMark kind="addition">{render(span.added, true)}</DiffMark>
              )}
            </>
          )}
        </Fragment>
      ))
    ) : (
      <DiffMark kind={row.kind === "added" ? "addition" : "removal"}>
        {render(block.text, true)}
      </DiffMark>
    );
  return (
    <RedlineBlock
      block={block}
      kind={row.kind}
      headingLevel={headingLevel}
      top={top}
    >
      {content}
    </RedlineBlock>
  );
}

function Fold({
  blocks,
  entries,
  headingLevel,
  top,
  onReveal,
}: {
  blocks: readonly Block[];
  entries: Entries | undefined;
  headingLevel: BodyProps["headingLevel"];
  top: number;
  onReveal: BodyProps["onReveal"];
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const [expanded, setExpanded] = useState(false);
  const opened = useRef<HTMLDivElement>(null);
  const lineCount = blocks.reduce((sum, block) => sum + block.lines, 0);
  const lines = number(lineCount);

  useLayoutEffect(() => {
    if (expanded) opened.current?.focus({ preventScroll: true });
  }, [expanded]);

  return (
    <>
      {expanded ? (
        <div
          className={cx(markdown.body, styles.opened)}
          ref={opened}
          tabIndex={-1}
        >
          <MarkdownBody
            preserveListStart
            markdown={blockMarkdown(blocks)}
            entries={entries}
            headingLevel={headingLevel}
            topDepth={top}
          />
        </div>
      ) : (
        <Button
          className={styles.fold}
          variant="ghost"
          aria-expanded={false}
          onClick={() => {
            setExpanded(true);
            onReveal(
              t("ui.diffView.diffView.unchangedLinesShown", {
                count: lineCount,
                formatted: lines,
              }),
            );
          }}
        >
          <span className={styles.foldLabel}>
            <Icon icon={ChevronRight} className={styles.foldIcon} />
            {t("ui.diffView.diffView.unchangedLines", {
              count: lineCount,
              formatted: lines,
            })}
          </span>
        </Button>
      )}
    </>
  );
}

export function InlineDiff({
  rows,
  context,
  entries,
  headingLevel,
  onReveal,
}: BodyProps) {
  const top = topDepth(
    rows.flatMap((row, index) => {
      if (row.kind === "changed") return [row.after];
      if (row.kind !== "unchanged") return [row.block];
      const fold = foldRange(row, index, rows.length, context);
      return fold
        ? [...row.blocks.slice(0, fold.leading), ...row.blocks.slice(fold.end)]
        : row.blocks;
    }),
  );
  return (
    <div
      className={cx(markdown.view, markdown.body, styles.prose, styles.inline)}
    >
      {rows.map((row, index) => {
        if (row.kind !== "unchanged") {
          return (
            <Redline
              row={row}
              key={index}
              side="inline"
              entries={entries}
              headingLevel={headingLevel}
              top={top}
            />
          );
        }

        const fold = foldRange(row, index, rows.length, context);
        return (
          <Fragment key={index}>
            <MarkdownBody
              preserveListStart
              markdown={blockMarkdown(
                fold ? row.blocks.slice(0, fold.leading) : row.blocks,
              )}
              entries={entries}
              headingLevel={headingLevel}
              topDepth={top}
            />
            {fold && (
              <>
                <Fold
                  blocks={row.blocks.slice(fold.leading, fold.end)}
                  onReveal={onReveal}
                  entries={entries}
                  headingLevel={headingLevel}
                  top={top}
                />
                <MarkdownBody
                  preserveListStart
                  markdown={blockMarkdown(row.blocks.slice(fold.end))}
                  entries={entries}
                  headingLevel={headingLevel}
                  topDepth={top}
                />
              </>
            )}
          </Fragment>
        );
      })}
    </div>
  );
}

export function ComparedDiff({
  rows,
  entries,
  headingLevel,
}: Omit<BodyProps, "context" | "onReveal">) {
  const t = useTranslations();
  const top = topDepth(
    rows.flatMap((row) =>
      row.kind === "changed"
        ? [row.before, row.after]
        : row.kind === "unchanged"
          ? row.blocks
          : [row.block],
    ),
  );
  return (
    <div
      className={styles.comparison}
      role="table"
      aria-label={t("ui.diffView.diffView.beforeAndAfter")}
    >
      <div className={styles.comparisonHead} role="row">
        <span role="columnheader">{t("ui.diffView.diffView.before")}</span>
        <span role="columnheader">{t("ui.diffView.diffView.after")}</span>
      </div>
      {rows.map((row, index) => (
        <div className={styles.comparisonRow} role="row" key={index}>
          {(["before", "after"] as const).map((side) => {
            const gap =
              (side === "before" && row.kind === "added") ||
              (side === "after" && row.kind === "removed");
            return (
              <div
                className={cx(
                  styles.cell,
                  markdown.view,
                  markdown.body,
                  styles.prose,
                )}
                data-variant="compact"
                data-gap={gap || undefined}
                role="cell"
                key={side}
              >
                {gap ? (
                  <VisuallyHidden>
                    {side === "before"
                      ? t("ui.diffView.diffView.notInEarlier")
                      : t("ui.diffView.diffView.removedInThis")}
                  </VisuallyHidden>
                ) : row.kind === "unchanged" ? (
                  <MarkdownBody
                    preserveListStart
                    markdown={blockMarkdown(row.blocks)}
                    entries={entries}
                    headingLevel={headingLevel}
                    topDepth={top}
                  />
                ) : (
                  <Redline
                    row={row}
                    side={side}
                    entries={entries}
                    headingLevel={headingLevel}
                    top={top}
                  />
                )}
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}
