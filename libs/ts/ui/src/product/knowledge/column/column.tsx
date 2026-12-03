"use client";

import { ChevronDown, ChevronRight, ChevronUp } from "lucide-react";
import { useState, type KeyboardEvent, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import { Button } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
import { coverColors, type CoverHue } from "../cover";
import { RowMark, type MarkCounts } from "../row-mark";
import styles from "./column.module.css";

type TrailBase = {
  id: string;
  name: string;
  counts: MarkCounts;
};

export type TrailItem = TrailBase &
  (
    | { kind: "folder"; hue: CoverHue; total: number }
    | { kind: "entry"; proposed?: boolean }
  );

export interface TrailRowProps {
  item: TrailItem;
  chosen?: boolean;
  expanded?: boolean;
  note?: string;
  phone?: boolean;
  onOpen: (keyboard: boolean) => void;
}

export function TrailRow({
  item,
  chosen,
  expanded,
  note,
  phone,
  onOpen,
}: TrailRowProps) {
  const folder = item.kind === "folder";
  const marked = Object.values(item.counts).some((count) => count > 0);
  return (
    <button
      type="button"
      className={cx(styles.row, folder && coverColors(item.hue))}
      data-trail-row=""
      data-row-id={item.id}
      data-marked={marked || undefined}
      data-folder={folder || undefined}
      data-phone={phone || undefined}
      aria-current={chosen || undefined}
      aria-expanded={expanded}
      onClick={(event) => {
        onOpen(event.detail === 0);
      }}
    >
      <span className={styles.rowIcon} aria-hidden="true">
        {folder ? (
          <i className={styles.book} />
        ) : (
          <svg
            className={styles.paper}
            viewBox="0 0 14 18"
            data-proposed={item.proposed || undefined}
          >
            <path d="M1.5 1h7l4 4v12h-11z" />
            <path d="M4 9h6M4 12.5h4" />
          </svg>
        )}
      </span>
      <span className={styles.rowName}>
        {item.name}
        {folder && (
          <Badge variant="total" className={styles.total} count={item.total} />
        )}
        {note && <small>{note}</small>}
      </span>
      {marked && (
        <span className={styles.rowMark}>
          <RowMark counts={item.counts} />
        </span>
      )}
      <span className={styles.rowEnd} aria-hidden="true">
        {folder ? (
          <Icon icon={ChevronRight} />
        ) : expanded !== undefined ? (
          <Icon icon={expanded ? ChevronUp : ChevronDown} />
        ) : null}
      </span>
    </button>
  );
}

const pageSize = 60;

export interface ColumnProps {
  id: string;
  name: string;
  items: readonly TrailItem[];
  root?: boolean;
  chosen?: string;
  phone?: boolean;
  tight?: boolean;
  letterHeadings?: boolean;
  onBack?: () => void;
  onOpen: (item: TrailItem, keyboard: boolean) => void;
  reading?: ReactNode;
  beforeRows?: ReactNode;
  afterRows?: ReactNode;
}

function firstLetter(value: string) {
  return Array.from(value)[0]?.toLocaleUpperCase();
}

export function Column({
  id,
  name,
  items,
  root,
  chosen,
  phone,
  tight,
  letterHeadings = true,
  onBack,
  onOpen,
  reading,
  beforeRows,
  afterRows,
}: ColumnProps) {
  const [paging, setPaging] = useState<{ forEntry?: string; page: number }>();
  const entries = items.filter(({ kind }) => kind === "entry");
  const folders = items.filter(({ kind }) => kind === "folder");
  const chosenIndex = entries.findIndex((entry) => entry.id === chosen);
  const pages = Math.ceil(entries.length / pageSize);
  const activePage = Math.min(
    Math.max(0, pages - 1),
    paging && paging.forEntry === chosen
      ? paging.page
      : Math.max(0, Math.floor(chosenIndex / pageSize)),
  );
  const visible = [
    ...folders,
    ...entries.slice(activePage * pageSize, (activePage + 1) * pageSize),
  ];

  function move(event: KeyboardEvent<HTMLElement>) {
    if (
      !(event.target instanceof HTMLButtonElement) ||
      !event.target.hasAttribute("data-trail-row")
    )
      return;
    const rows = Array.from(
      event.currentTarget.querySelectorAll<HTMLButtonElement>(
        ":scope > ul > li > button[data-trail-row], :scope > ul > li > h2 > button[data-trail-row]",
      ),
    );
    const row = event.target;
    if (!rows.includes(row)) return;
    if (event.key === "ArrowLeft" && onBack) {
      event.preventDefault();
      onBack();
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      if (row.getAttribute("aria-expanded") !== "true") row.click();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next =
        rows[rows.indexOf(row) + (event.key === "ArrowDown" ? 1 : -1)];
      next?.focus();
      if (
        next &&
        !next.hasAttribute("data-folder") &&
        next.getAttribute("aria-expanded") !== "true"
      ) {
        next.click();
      }
    }
  }

  return (
    <nav
      className={styles.column}
      aria-label={root ? "Knowledge folders" : name}
      onKeyDown={move}
      data-column=""
      data-phone={phone || undefined}
      data-tight={tight || undefined}
      tabIndex={-1}
      data-trail-track={id}
    >
      {!root && !phone && <h2 className={styles.columnTitle}>{name}</h2>}
      {beforeRows}
      <ul
        className={styles.rows}
        data-has-path={Boolean(beforeRows) || undefined}
      >
        {visible.map((item, index) => {
          const isEntry = item.kind === "entry";
          const expanded = phone && isEntry ? chosen === item.id : undefined;
          const previous = visible[index - 1];
          const letter = firstLetter(item.name);
          const showLetter =
            letterHeadings &&
            pages > 1 &&
            isEntry &&
            (previous?.kind !== "entry" ||
              firstLetter(previous.name) !== letter);
          const row = (
            <TrailRow
              item={item}
              phone={phone}
              chosen={(!phone || !isEntry) && chosen === item.id}
              expanded={expanded}
              onOpen={(keyboard) => {
                onOpen(item, keyboard);
              }}
            />
          );
          return (
            <li key={item.id} data-open={expanded || undefined}>
              {showLetter && <p className={styles.letter}>{letter}</p>}
              {phone && isEntry ? (
                <h2 className={styles.rowHeading}>{row}</h2>
              ) : (
                row
              )}
              {expanded && reading}
            </li>
          );
        })}
      </ul>
      {pages > 1 && (
        <div className={styles.paging} aria-label="Entry pages">
          <Button
            variant="secondary"
            size={phone ? "touch" : "lg"}
            disabled={activePage === 0}
            onClick={() => {
              setPaging({ forEntry: chosen, page: activePage - 1 });
            }}
          >
            Previous
          </Button>
          <span role="status">
            {activePage + 1} of {pages}
          </span>
          <Button
            variant="secondary"
            size={phone ? "touch" : "lg"}
            disabled={activePage + 1 === pages}
            onClick={() => {
              setPaging({ forEntry: chosen, page: activePage + 1 });
            }}
          >
            Next
          </Button>
        </div>
      )}
      {afterRows}
    </nav>
  );
}
