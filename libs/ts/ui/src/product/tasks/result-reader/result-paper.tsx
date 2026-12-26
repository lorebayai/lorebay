"use client";

import { useTranslations } from "#translator";
import { cx } from "../../../styles/cx";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { Icon } from "../../../icon";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { ChevronDown } from "lucide-react";
import type { Translate } from "../../../../messages";
import { DiffMark } from "../../../patterns/diff-view/diff-body";
import { renderMarkdownInline } from "../../../patterns/markdown-view/markdown-body";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { showScrollEdges } from "../../../styles/scroll-edges";
import { blockChanged, type Block, type Doc, type Text } from "./document";
import css from "./result-paper.module.css";
import { isolateValues } from "../../../primitives/ltr-value";

/** The type a document is set in, for passages shown outside their file. */
export const ink = css.ink;

function inlineWords(text: string) {
  return renderMarkdownInline(text, undefined).map((node, index) =>
    typeof node === "string" ? (
      <Fragment key={index}>
        {node.split(/([\w.+-]+@[\w-]+(?:\.[\w-]+)+)/).map((piece, part) =>
          part % 2 ? (
            <InlineOverflow as="span" key={part} className={css.address}>
              {piece}
            </InlineOverflow>
          ) : (
            piece
          ),
        )}
      </Fragment>
    ) : (
      node
    ),
  );
}

export function Words({
  text,
  changes,
  version = 2,
  side,
}: {
  text: Text;
  changes?: boolean;
  version?: number;
  side?: "older" | "newer";
}) {
  if (typeof text === "string") return inlineWords(text);
  return (
    <>
      {text.map((run, index) => {
        if (typeof run === "string")
          return <Fragment key={index}>{inlineWords(run)}</Fragment>;
        if (!changes) {
          const earlier = side === undefined ? version === 1 : side === "older";
          return (
            <Fragment key={index}>
              {inlineWords((earlier ? run.was : run.now) ?? "")}
            </Fragment>
          );
        }
        if (side) {
          const words = side === "older" ? run.was : run.now;
          if (!words) return null;
          return (
            <Fragment key={index}>
              <DiffMark
                kind={side === "older" ? "removal" : "addition"}
                variant="passage"
              >
                {words}
              </DiffMark>
            </Fragment>
          );
        }
        return (
          <Fragment key={index}>
            {run.was && (
              <DiffMark kind="removal" variant="passage">
                {run.was}
              </DiffMark>
            )}
            {run.was && run.now && " "}
            {run.now && (
              <DiffMark kind="addition" variant="passage">
                {run.now}
              </DiffMark>
            )}
          </Fragment>
        );
      })}
    </>
  );
}

/** A table that scrolls sideways, fading the edge where more of it follows. */
function TableFrame({
  children,
  label,
}: {
  children: ReactNode;
  label?: string;
}) {
  const t = useTranslations();
  const frame = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = frame.current;
    if (!element) return;
    const update = () => {
      showScrollEdges(element);
    };
    update();
    element.addEventListener("scroll", update, { passive: true });
    const observer = new ResizeObserver(update);
    observer.observe(element);
    for (const child of element.children) observer.observe(child);
    return () => {
      element.removeEventListener("scroll", update);
      observer.disconnect();
    };
  }, []);
  return (
    <div
      ref={frame}
      className={css.tableScroll}
      tabIndex={0}
      role="region"
      aria-label={label ?? t("ui.tasks.resultPaper.tableScroll")}
    >
      {children}
    </div>
  );
}

export function BlockView({
  block,
  changes,
  marked,
  version,
  side,
  answerLevel = 4,
}: {
  block: Block;
  changes?: boolean;
  marked?: boolean;
  version?: number;
  side?: "older" | "newer";
  answerLevel?: 3 | 4;
}) {
  const t = useTranslations();
  const AnswerHeading = answerLevel === 4 ? "h4" : "h3";
  switch (block.kind) {
    case "title":
      return (
        <h2 className={css.title} dir="auto">
          {isolateValues(block.text)}
        </h2>
      );
    case "lead":
      return (
        <p className={css.lead} dir="auto">
          <Words
            text={block.text}
            changes={changes}
            version={version}
            side={side}
          />
        </p>
      );
    case "heading":
      return (
        <h3 className={css.heading} dir="auto">
          {isolateValues(block.text)}
        </h3>
      );
    case "table":
      return (
        <TableFrame
          label={
            side === "older"
              ? t("ui.tasks.resultPaper.olderTableScroll")
              : side === "newer"
                ? t("ui.tasks.resultPaper.newerTableScroll")
                : undefined
          }
        >
          <table className={css.table}>
            <thead>
              <tr>
                {block.head.map((cell, index) =>
                  !cell.trim() && index === 0 ? (
                    <td key={index} />
                  ) : (
                    <th key={index} scope="col">
                      <bdi>{isolateValues(cell)}</bdi>
                    </th>
                  ),
                )}
              </tr>
            </thead>
            <tbody>
              {block.rows.map((row, index) => (
                <tr key={index}>
                  {row.map((cell, column) =>
                    column === 0 ? (
                      <th key={column} scope="row">
                        <bdi>
                          <Words
                            text={cell}
                            changes={changes}
                            version={version}
                            side={side}
                          />
                        </bdi>
                      </th>
                    ) : (
                      <td key={column}>
                        <bdi>
                          <Words
                            text={cell}
                            changes={changes}
                            version={version}
                            side={side}
                          />
                        </bdi>
                      </td>
                    ),
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </TableFrame>
      );
    case "answer":
      return (
        <section className={css.answer} data-marked={marked || undefined}>
          <AnswerHeading dir="auto">
            <span className={css.number}>{block.n}</span>
            <span>{isolateValues(block.ask)}</span>
          </AnswerHeading>
          <p dir="auto">
            <Words
              text={block.text}
              changes={changes}
              version={version}
              side={side}
            />
          </p>
        </section>
      );
    case "field":
      return (
        <p className={css.field}>
          <span>
            <bdi>{isolateValues(block.label)}</bdi>
          </span>
          <span>
            <bdi>
              <Words
                text={block.text}
                changes={changes}
                version={version}
                side={side}
              />
            </bdi>
          </span>
        </p>
      );
    case "text":
      if (block.pre && typeof block.text === "string")
        return (
          <pre className={css.pre} dir="ltr">
            <code>{block.text}</code>
          </pre>
        );
      if (block.literal && typeof block.text === "string")
        return <p className={css.literal}>{block.text}</p>;
      return (
        <p className={css.text} dir="auto">
          <Words
            text={block.text}
            changes={changes}
            version={version}
            side={side}
          />
        </p>
      );
    case "list": {
      const items = block.items.map((item, index) => (
        <li key={index}>
          <Words text={item} changes={changes} version={version} side={side} />
        </li>
      ));
      return block.ordered ? (
        <ol className={css.list} start={block.start} dir="auto">
          {items}
        </ol>
      ) : (
        <ul className={css.list} dir="auto">
          {items}
        </ul>
      );
    }
    case "button":
      return <p className={css.cta}>{block.text}</p>;
  }
}

function foldWords(t: Translate, blocks: readonly Block[]) {
  const numbers = blocks.flatMap((block) =>
    block.kind === "answer" ? [block.n] : [],
  );
  const first = numbers[0];
  const last = numbers.at(-1);
  if (first === undefined || last === undefined)
    return t("ui.tasks.resultPaper.sameAsBefore");
  if (numbers.length === 1)
    return t("ui.tasks.resultPaper.answerSame", { first });
  return t("ui.tasks.resultPaper.answersSame", { first, last });
}

function Run({
  blocks,
  draw,
}: {
  blocks: readonly Block[];
  draw: (block: Block, changed: boolean) => ReactNode;
}) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Fold
        open={open}
        onOpen={() => {
          setOpen(!open);
        }}
      >
        {foldWords(t, blocks)}
      </Fold>
      {open && blocks.map((block) => draw(block, false))}
    </>
  );
}

/** The places that changed since the version before, with the rest folded between them. */
export function Redline({
  doc,
  draw,
  keep,
}: {
  doc: Doc;
  draw: (block: Block, changed: boolean) => ReactNode;
  keep?: (block: Block) => boolean;
}) {
  const parts: ReactNode[] = [];
  let same: Block[] = [];
  const flush = () => {
    const first = same[0];
    if (first && same.some(({ kind }) => kind !== "title" && kind !== "lead"))
      parts.push(<Run key={first.id} blocks={same} draw={draw} />);
    same = [];
  };
  for (const block of doc.pages.flat()) {
    const changed = blockChanged(block);
    if (changed || keep?.(block)) {
      flush();
      parts.push(draw(block, changed));
    } else same.push(block);
  }
  flush();
  return <>{parts}</>;
}

/** The whole file on paper, page after page. With `folded`, only what changed, on one page. */
export function Paper({
  doc,
  folded,
  continuous,
  marked,
  askNumber,
  aside,
  from,
  after,
  className,
  version,
  keep,
  phonePassage,
  focusId,
}: {
  doc: Doc;
  folded?: boolean;
  /** The pages run on as one, with no folio between them. */
  continuous?: boolean;
  marked?: (block: Block) => boolean;
  /** The number of the ask on a block, drawn beside it where notes sit in the margin. */
  askNumber?: (block: Block) => number | undefined;
  aside?: (block: Block) => ReactNode;
  /** The block the reading starts at; everything before it is left out. */
  from?: string;
  /** Closes the last page. */
  after?: ReactNode;
  className?: string;
  version?: number;
  keep?: (block: Block) => boolean;
  phonePassage?: boolean;
  focusId?: string;
}) {
  const t = useTranslations();
  const first = Math.max(
    0,
    from
      ? doc.pages.findIndex((blocks) => blocks.some(({ id }) => id === from))
      : 0,
  );
  const pages = doc.pages
    .map((blocks, index) => ({
      index,
      blocks:
        from && index === first
          ? blocks.slice(
              Math.max(
                0,
                blocks.findIndex(({ id }) => id === from),
              ),
            )
          : blocks,
    }))
    .slice(first);
  const titleVisible =
    !folded && pages[0]?.blocks.some(({ kind }) => kind === "title");
  const sectionAnswers = new Set<string>();
  let sectionOpen = false;
  if (!folded) {
    for (const { blocks } of pages) {
      for (const block of blocks) {
        if (block.kind === "title") sectionOpen = false;
        if (block.kind === "heading") sectionOpen = true;
        if (block.kind === "answer" && sectionOpen)
          sectionAnswers.add(block.id);
      }
    }
  }
  const draw = (block: Block, changed = false) => {
    const note = aside?.(block);
    const ask = (note && askNumber?.(block)) || undefined;
    const trailing =
      block.kind === "text" && block.pre && typeof block.text === "string"
        ? block.text.match(/\n+$/u)
        : null;
    const preTrail = trailing ? trailing[0].length : 0;
    return (
      <div
        key={block.id}
        className={css.block}
        data-kind={block.kind}
        data-block={block.id}
        data-pre={(block.kind === "text" && block.pre) || undefined}
        data-ask={ask}
        style={
          preTrail ? ({ "--pre-trail": preTrail } as CSSProperties) : undefined
        }
        tabIndex={note || block.id === focusId ? -1 : undefined}
      >
        <div
          className={css.passage}
          data-ask={ask}
          data-block-passage=""
          tabIndex={-1}
        >
          <BlockView
            block={block}
            changes={changed}
            marked={marked?.(block)}
            version={version}
            answerLevel={sectionAnswers.has(block.id) ? 4 : 3}
          />
        </div>
        {note && <div className={css.note}>{note}</div>}
      </div>
    );
  };
  const drawBlocks = (blocks: readonly Block[]) => {
    const drawn: ReactNode[] = [];
    let pre: Block[] = [];
    const flush = () => {
      const first = pre[0];
      if (!first) return;
      if (pre.length === 1) drawn.push(draw(first));
      else
        drawn.push(
          <div key={`pre-${first.id}`} className={css.preGroup}>
            {pre.map((block) => draw(block))}
          </div>,
        );
      pre = [];
    };
    for (const block of blocks) {
      if (block.kind === "text" && block.pre) pre.push(block);
      else {
        flush();
        drawn.push(draw(block));
      }
    }
    flush();
    return drawn;
  };
  return (
    <div
      className={cx(css.paper, css.ink, className)}
      data-notes={aside ? "" : undefined}
      data-continuous={continuous || undefined}
      data-passage={Boolean(from) || undefined}
      data-phone-passage={(phonePassage && Boolean(from)) || undefined}
      data-prose=""
      tabIndex={0}
    >
      {!titleVisible && (
        <VisuallyHidden render={<h2 />}>{doc.title}</VisuallyHidden>
      )}
      {folded ? (
        <div className={css.page} data-folded="">
          <Redline
            doc={{ ...doc, pages: pages.map(({ blocks }) => blocks) }}
            draw={draw}
            keep={keep}
          />
          {after}
        </div>
      ) : continuous ? (
        <div className={css.page}>
          {pages.flatMap(({ blocks }) => drawBlocks(blocks))}
          {after}
        </div>
      ) : (
        pages.map(({ blocks, index }) => (
          <div key={index} className={css.page}>
            {drawBlocks(blocks)}
            {doc.pages.length > 1 && (
              <p className={css.folio}>
                {t("ui.tasks.resultPaper.folio", {
                  page: index + 1,
                  total: doc.pages.length,
                })}
              </p>
            )}
            {index === doc.pages.length - 1 && after}
          </div>
        ))
      )}
    </div>
  );
}

export function Fold({
  open,
  onOpen,
  children,
}: {
  open?: boolean;
  onOpen: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className={css.fold}
      data-reader-fold=""
      aria-expanded={open ?? false}
      onClick={onOpen}
    >
      <Icon icon={ChevronDown} />
      <span>{children}</span>
    </button>
  );
}
