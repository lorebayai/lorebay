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
import { wholeLink } from "../markdown-view/link-destination";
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
import {
  drawnText,
  drawsNothing,
  reviewAddress,
  reviewProse,
  reviewSource,
  reviewText,
} from "../markdown-view/review-text";
import { blockMarkdown, markdownSpanComparer, type DiffRow } from "./diff";
import styles from "./diff-view.module.css";

type Entries = Readonly<Record<string, MarkdownEntryLink>>;
type Unchanged = Extract<DiffRow, { kind: "unchanged" }>;
type Changed = Exclude<DiffRow, Unchanged>;
type Block = Unchanged["blocks"][number];
type Side = "inline" | "before" | "after";
type RedlineRun = { text: string; kind?: "addition" | "removal" };

type BodyProps = {
  rows: readonly DiffRow[];
  entries?: Entries;
  context: "folded" | "full" | "changedOnly";
  onReveal: (message: string) => void;
  headingLevel: 1 | 2 | 3 | 4;
};

export function DiffMark({
  kind,
  children,
  variant,
  showLabel = true,
}: {
  variant?: "passage";
  kind: "addition" | "removal";
  children: ReactNode;
  showLabel?: boolean;
}) {
  const t = useTranslations();
  const Mark = kind === "addition" ? "ins" : "del";
  return (
    <Mark className={styles[kind]} data-variant={variant}>
      {/* The label must not set the direction of a dir="auto" parent. */}
      {showLabel && (
        <VisuallyHidden dir="auto">
          {" "}
          {kind === "addition"
            ? t("ui.diffView.diffView.addedPrefix")
            : t("ui.diffView.diffView.removedPrefix")}{" "}
        </VisuallyHidden>
      )}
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
  const shown = wholeLink(text);
  return (
    <>
      {shown?.image || !shown?.label
        ? reviewProse(shown?.label ?? "")
        : renderMarkdownInline(text, entries, { review: true })}
      {side !== "after" && (
        <DiffMark kind="removal">
          {reviewAddress(wholeLink(removed)?.target ?? removed)}
        </DiffMark>
      )}
      {side !== "before" && (
        <DiffMark kind="addition">
          {reviewAddress(wholeLink(added)?.target ?? added)}
        </DiffMark>
      )}
    </>
  );
}

const looksAlike = ({ removed, added }: { removed: string; added: string }) =>
  drawnText(removed) === drawnText(added);

function renderRun(
  kind: RedlineRun["kind"],
  content: ReactNode,
  showLabel = true,
) {
  return kind ? (
    <DiffMark kind={kind} showLabel={showLabel}>
      {content}
    </DiffMark>
  ) : (
    content
  );
}

function TableSource({ runs }: { runs: readonly RedlineRun[] }) {
  const whole = runs.length === 1 ? runs[0]?.kind : undefined;
  const source: ReactNode[] = [];
  let cell: ReactNode[] = [];
  const finishCell = () => {
    if (cell.length)
      source.push(
        <bdi dir="ltr" key={source.length}>
          {cell}
        </bdi>,
      );
    cell = [];
  };
  for (const run of runs) {
    let showLabel = true;
    // A blank edit stays whole: its line breaks show as codes, not as cell ends.
    const blank = run.kind !== undefined && !run.text.trim();
    // Isolate each cell so neutral pipe characters cannot join adjacent RTL runs.
    for (const part of blank ? [run.text] : run.text.split(/([|\n])/u)) {
      if (!part) continue;
      const separator = part === "|" || part === "\n";
      const content = renderRun(
        whole ? undefined : run.kind,
        separator ? part : reviewSource(part, blank),
        showLabel,
      );
      showLabel = false;
      if (separator) {
        finishCell();
        source.push(<Fragment key={source.length}>{content}</Fragment>);
      } else {
        cell.push(<Fragment key={cell.length}>{content}</Fragment>);
      }
    }
  }
  finishCell();
  return renderRun(whole, source);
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
  const runs: RedlineRun[] =
    row.kind === "changed"
      ? row.spans.flatMap<RedlineRun>((span) => {
          if ("same" in span) return [{ text: span.same }];
          const edits: RedlineRun[] = [];
          if (side !== "after" && span.removed)
            edits.push({ text: span.removed, kind: "removal" });
          if (side !== "before" && span.added)
            edits.push({ text: span.added, kind: "addition" });
          return edits;
        })
      : [
          {
            text: block.text,
            kind: row.kind === "added" ? "addition" : "removal",
          },
        ];
  const render = (text: string, changed = false, reveal = false) => {
    const blank = changed && !text.trim();
    if (block.kind === "source") return reviewSource(text, blank);
    // Emphasis or code around only unseen characters draws nothing: show the source.
    return block.kind === "code" || (changed && drawsNothing(text))
      ? reviewText(text, blank)
      : renderMarkdownInline(text, entries, {
          review: true,
          reveal,
          showAddress: changed ? reviewAddress : undefined,
        });
  };
  const renderSpans = (spans: Extract<DiffRow, { kind: "changed" }>["spans"]) =>
    spans.map((span, index) => (
      <Fragment key={index}>
        {"same" in span ? (
          render(span.same)
        ) : span.addressOnly ? (
          addressChange(span.removed, span.added, side, entries)
        ) : (
          <>
            {side !== "after" && span.removed && (
              <DiffMark kind="removal">
                {render(span.removed, true, looksAlike(span))}
              </DiffMark>
            )}
            {side !== "before" && span.added && (
              <DiffMark kind="addition">
                {render(span.added, true, looksAlike(span))}
              </DiffMark>
            )}
          </>
        )}
      </Fragment>
    ));
  if (block.kind === "table") {
    let renamed = false;
    if (row.kind === "changed") {
      const before = parseMarkdown(row.before.source)[0];
      const after = parseMarkdown(row.after.source)[0];
      renamed =
        before?.kind === "table" &&
        after?.kind === "table" &&
        JSON.stringify(before.columns) !== JSON.stringify(after.columns);
      if (
        before?.kind === "table" &&
        after?.kind === "table" &&
        before.columns.length === after.columns.length &&
        before.rows.length === after.rows.length &&
        before.rows.every(
          ({ cells }, index) =>
            cells.length === after.rows[index]?.cells.length,
        )
      ) {
        const compare = markdownSpanComparer();
        return (
          <div className={styles.redline} data-change="changed">
            <MarkdownTable
              {...(side === "before" ? before : after)}
              entries={entries}
              review
              keepHeader={renamed}
              renderCell={(_text, column, line) => {
                const left =
                  line === undefined
                    ? before.columns
                    : before.rows[line]?.cells;
                const right =
                  line === undefined ? after.columns : after.rows[line]?.cells;
                return renderSpans(
                  compare(left?.[column] ?? "", right?.[column] ?? ""),
                );
              }}
            />
          </div>
        );
      }
    }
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
              // Only the header can show a rename, or any mark when every cell is blank.
              keepHeader={
                renamed ||
                table.rows.every(({ cells }) => cells.every(drawsNothing))
              }
              renderCell={(text) => (
                <DiffMark kind={mark}>{render(text, true)}</DiffMark>
              )}
            />
          ) : (
            <TableSource runs={[{ text: value.source, kind: mark }]} />
          )}
        </div>
      );
    });
  }
  const content =
    row.kind === "changed" ? (
      renderSpans(row.spans)
    ) : (
      <DiffMark kind={row.kind === "added" ? "addition" : "removal"}>
        {render(block.text, true, !drawnText(block.text))}
      </DiffMark>
    );
  return (
    <RedlineBlock
      block={block}
      kind={row.kind}
      headingLevel={headingLevel}
      top={top}
    >
      {block.kind === "source" && /^\s*\|/u.test(block.source) ? (
        <TableSource runs={runs} />
      ) : (
        content
      )}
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
            review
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
      if (context === "changedOnly") return [];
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

        if (context === "changedOnly") return null;
        const fold = foldRange(row, index, rows.length, context);
        return (
          <Fragment key={index}>
            <MarkdownBody
              review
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
                  review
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
                    review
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

function wordCount(text: string): number {
  return text.trim().split(/\s+/u).filter(Boolean).length;
}

function removalOnlyWordCount(rows: readonly DiffRow[]): number {
  let removed = 0;
  for (const row of rows) {
    if (row.kind === "added") return 0;
    if (row.kind === "removed") {
      removed += wordCount(row.block.text);
      continue;
    }
    if (row.kind === "changed") {
      for (const span of row.spans) {
        if ("same" in span) continue;
        if (span.added.trim()) return 0;
        removed += wordCount(span.removed);
      }
    }
  }
  return removed;
}

export function StackedDiff({
  rows,
  entries,
  headingLevel,
}: Omit<BodyProps, "context" | "onReveal">) {
  const t = useTranslations();
  const { number } = useFormats();
  const top = topDepth(
    rows.flatMap((row) =>
      row.kind === "changed"
        ? [row.before, row.after]
        : row.kind === "unchanged"
          ? row.blocks
          : [row.block],
    ),
  );
  const removedOnly = removalOnlyWordCount(rows);
  const renderSide = (side: "before" | "after") =>
    rows.map((row, index) => {
      if (
        (side === "before" && row.kind === "added") ||
        (side === "after" && row.kind === "removed")
      ) {
        return null;
      }
      if (row.kind === "unchanged") {
        return (
          <MarkdownBody
            key={index}
            review
            markdown={blockMarkdown(row.blocks)}
            entries={entries}
            headingLevel={headingLevel}
            topDepth={top}
          />
        );
      }
      return (
        <Redline
          key={index}
          row={row}
          side={side}
          entries={entries}
          headingLevel={headingLevel}
          top={top}
        />
      );
    });
  return (
    <div
      className={styles.stacked}
      aria-label={t("ui.diffView.diffView.beforeAndAfter")}
    >
      <div className={styles.stackedBlock}>
        <div className={styles.stackedHead}>
          <span className={styles.stackedLabel}>
            {t("ui.diffView.diffView.now")}
          </span>
        </div>
        <div className={cx(markdown.view, markdown.body, styles.prose)}>
          {renderSide("before")}
        </div>
      </div>
      <div className={styles.stackedBlock}>
        <div className={styles.stackedHead}>
          <span className={styles.stackedLabel}>
            {t("ui.diffView.diffView.new")}
          </span>
          {removedOnly > 0 && (
            <span className={styles.stackedCount}>
              {t("ui.diffView.diffView.wordsRemoved", {
                count: removedOnly,
                formatted: number(removedOnly, { useGrouping: false }),
              })}
            </span>
          )}
        </div>
        <div className={cx(markdown.view, markdown.body, styles.prose)}>
          {renderSide("after")}
        </div>
      </div>
    </div>
  );
}
