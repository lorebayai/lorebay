"use client";

import { useId, useLayoutEffect, useRef, useState } from "react";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import {
  CheckIndicator,
  type PeriodGridColumn,
  type PeriodGridFold,
  type PeriodGridLabels,
  type PeriodGridProps,
} from "./period-grid";
import styles from "./period-grid.module.css";

type ShownColumn =
  | { kind: "column"; column: PeriodGridColumn }
  | { kind: "folded"; id: string; count: number; fold: PeriodGridFold };

export function foldColumns(
  columns: readonly PeriodGridColumn[],
  fold?: (columns: readonly PeriodGridColumn[]) => PeriodGridFold,
): ShownColumn[] {
  const shown: ShownColumn[] = [];
  let run: PeriodGridColumn[] = [];
  const flush = () => {
    if (fold && run.length > 1)
      shown.push({
        kind: "folded",
        id: run.map(({ id }) => id).join("+"),
        count: run.length,
        fold: fold(run),
      });
    else for (const column of run) shown.push({ kind: "column", column });
    run = [];
  };
  for (const column of columns) {
    if (column.quiet && !column.current) run.push(column);
    else {
      flush();
      shown.push({ kind: "column", column });
    }
  }
  flush();
  return shown;
}

type TableProps = Extract<PeriodGridProps, { variant: "table" }>;

export function TableContent({
  variant,
  name,
  columns,
  groups,
  fold,
  renderCheck,
  text,
}: Pick<
  TableProps,
  "variant" | "name" | "columns" | "groups" | "fold" | "renderCheck"
> & {
  text: PeriodGridLabels;
}) {
  const shown: { item: ShownColumn; key: string }[] = [];
  let columnIndex = 0;
  for (const item of foldColumns(columns, fold)) {
    if (item.kind === "column") {
      columnIndex += 1;
      shown.push({ item, key: `column:${item.column.id}` });
      continue;
    }
    const ids = columns
      .slice(columnIndex, columnIndex + item.count)
      .map(({ id }) => id);
    columnIndex += item.count;
    shown.push({ item, key: `folded:${JSON.stringify(ids)}` });
  }
  const nonemptyGroups = groups.filter((rows) => rows.length > 0);
  const columnKey = JSON.stringify(shown.map(({ key }) => key));
  const captionId = useId();
  const frameRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const tableRef = useRef<HTMLTableElement>(null);
  const labelRef = useRef<HTMLTableCellElement>(null);
  const [overflowing, setOverflowing] = useState(false);

  useLayoutEffect(() => {
    const frame = frameRef.current;
    const scroll = scrollRef.current;
    const table = tableRef.current;
    const label = labelRef.current;
    if (!frame || !scroll || !table || !label) return;

    const disclosure = scroll.closest("details");
    let positioned = false;
    const updateEdges = () => {
      const offset = Math.abs(scroll.scrollLeft);
      const max = scroll.scrollWidth - scroll.clientWidth;
      frame.toggleAttribute("data-overflow-start", offset > 0);
      // The integer scroll width and fractional offset can round differently.
      frame.toggleAttribute("data-overflow-end", max - offset > 1);
    };
    const measure = () => {
      const width = scroll.clientWidth;
      if (!width || !scroll.checkVisibility()) return;

      frame.toggleAttribute(
        "data-pinned",
        label.getBoundingClientRect().width <= width / 2,
      );
      const max = scroll.scrollWidth - width;
      if (!positioned) {
        const rtl = getComputedStyle(scroll).direction === "rtl";
        scroll.scrollTo({ left: rtl ? -max : max, behavior: "instant" });
        positioned = true;
      }
      setOverflowing(max > 0);
      updateEdges();
    };
    const observer = new ResizeObserver(measure);
    observer.observe(scroll);
    observer.observe(table);
    observer.observe(label);
    disclosure?.addEventListener("toggle", measure);
    scroll.addEventListener("scroll", updateEdges, { passive: true });
    measure();
    return () => {
      observer.disconnect();
      disclosure?.removeEventListener("toggle", measure);
      scroll.removeEventListener("scroll", updateEdges);
    };
  }, [columnKey]);

  return (
    <div ref={frameRef} className={styles.tableFrame}>
      <div
        ref={scrollRef}
        className={styles.tableScroll}
        tabIndex={overflowing ? 0 : undefined}
        role={overflowing ? "region" : undefined}
        aria-labelledby={overflowing ? captionId : undefined}
      >
        <table ref={tableRef} className={styles.table} data-variant={variant}>
          <VisuallyHidden id={captionId} render={<caption />}>
            {name}
          </VisuallyHidden>
          <thead>
            <tr>
              <td ref={labelRef} />
              {shown.map(({ item, key }) => {
                if (item.kind === "folded") {
                  return (
                    <th scope="col" key={key}>
                      {item.fold.label}
                      <VisuallyHidden> {item.fold.description}</VisuallyHidden>
                    </th>
                  );
                }
                const { label, note, current } = item.column;
                return (
                  <th
                    scope="col"
                    key={key}
                    data-current={current ? "" : undefined}
                    aria-current={current ? "true" : undefined}
                  >
                    {label}
                    {note && (
                      <>
                        {" "}
                        <small className={styles.tableNote}>{note}</small>
                      </>
                    )}
                  </th>
                );
              })}
            </tr>
          </thead>
          {nonemptyGroups.map((rows, index) => (
            <tbody key={rows[0]?.id ?? index}>
              {rows.map((row) => (
                <tr key={row.id}>
                  <th scope="row" data-eyebrow={row.eyebrow || undefined}>
                    {row.label}
                  </th>
                  {shown.map(({ item, key }) => {
                    const current =
                      item.kind === "column" && item.column.current;
                    const cell =
                      item.kind === "column"
                        ? row.cells[item.column.id]
                        : item.fold.cells[row.id];
                    const mark = cell?.mark;

                    return (
                      <td
                        key={key}
                        data-current={current ? "" : undefined}
                        data-alert={cell?.alert || undefined}
                      >
                        {mark && (
                          <>
                            <VisuallyHidden>
                              {text.checks[mark]}{" "}
                            </VisuallyHidden>
                            <span
                              className={styles.tableMark}
                              aria-hidden="true"
                            >
                              <CheckIndicator
                                state={mark}
                                size="sm"
                                renderCheck={renderCheck}
                              />
                            </span>
                          </>
                        )}
                        {cell?.lines?.[0]}
                        {cell?.lines?.slice(1).map((line, lineIndex) => (
                          <div key={lineIndex}>{line}</div>
                        ))}
                        {cell?.content}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          ))}
        </table>
      </div>
    </div>
  );
}
