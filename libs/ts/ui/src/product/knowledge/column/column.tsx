"use client";

import { personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { ChevronDown, ChevronUp } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
import { useFormats } from "../../../format";
import { Button } from "../../../primitives/button";
import type { PaginationLabels } from "../../../primitives/pagination";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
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
  /** The row's own address. A plain click still opens it through `onOpen`. */
  href?: string;
  onOpen: (keyboard: boolean) => void;
}

export function TrailRow({
  item,
  chosen,
  expanded,
  note,
  phone,
  href,
  onOpen,
}: TrailRowProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const folder = item.kind === "folder";
  const marked = item.counts.review > 0 || item.counts.fix > 0;
  const attributes = {
    className: cx(styles.row, folder && coverColors(item.hue)),
    "data-trail-row": "",
    "data-row-id": item.id,
    "data-marked": marked || undefined,
    "data-folder": folder || undefined,
    "data-phone": phone || undefined,
    "aria-current": chosen || undefined,
    "aria-expanded": expanded,
  };
  const content = (
    <>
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
        {!folder && item.proposed && (
          <>
            <VisuallyHidden>
              {t("ui.knowledge.column.proposedEntry")}
            </VisuallyHidden>{" "}
          </>
        )}
        <span className={styles.rowTitle} dir="auto" title={item.name}>
          {item.name}
        </span>
        {folder && <small>{number(item.total)}</small>}
        {note && <small>{note}</small>}
      </span>
      {marked && (
        <span className={styles.rowMark}>
          <RowMark counts={item.counts} />
        </span>
      )}
      {expanded !== undefined && (
        <span className={styles.rowEnd} aria-hidden="true">
          <Icon icon={expanded ? ChevronUp : ChevronDown} />
        </span>
      )}
    </>
  );
  return href ? (
    <a
      {...attributes}
      href={href}
      onClick={(event) => {
        if (
          event.defaultPrevented ||
          event.button !== 0 ||
          event.altKey ||
          event.ctrlKey ||
          event.metaKey ||
          event.shiftKey
        )
          return;
        event.preventDefault();
        onOpen(event.detail === 0);
      }}
    >
      {content}
    </a>
  ) : (
    <button
      type="button"
      {...attributes}
      onClick={(event) => {
        onOpen(event.detail === 0);
      }}
    >
      {content}
    </button>
  );
}

const defaultPageSize = 60;

function isOpen(row: HTMLElement) {
  return (
    row.hasAttribute("aria-current") ||
    row.getAttribute("aria-expanded") === "true"
  );
}

export interface ColumnProps {
  id: string;
  name: string;
  items: readonly TrailItem[];
  root?: boolean;
  chosen?: string;
  /** Goes up when the open entry is opened again, so a column paged away shows it. */
  opened?: number;
  phone?: boolean;
  tight?: boolean;
  letterHeadings?: boolean;
  pageSize?: number;
  onBack?: () => void;
  hrefFor?: (item: TrailItem) => string | undefined;
  onOpen: (item: TrailItem, keyboard: boolean) => void;
  reading?: ReactNode;
  beforeRows?: ReactNode;
  afterRows?: ReactNode;
}

function firstLetter(value: string) {
  return personInitials(value, 1);
}

/** The words of a column's pager, for any list paged the same way. */
export function useColumnPageLabels(): PaginationLabels {
  const t = useTranslations();
  return {
    previous: t("ui.knowledge.column.previous"),
    previousPage: t("ui.knowledge.column.previousPage"),
    next: t("ui.knowledge.column.next"),
    nextPage: t("ui.knowledge.column.nextPage"),
    page: (page) => t("ui.knowledge.column.page", { page }),
    range: (range, total) =>
      t.rich("ui.knowledge.column.range", {
        range: () => range,
        total: () => total,
      }),
  };
}

export function Column({
  id,
  name,
  items,
  root,
  chosen,
  opened = 0,
  phone,
  tight,
  letterHeadings = true,
  pageSize = defaultPageSize,
  onBack,
  hrefFor,
  onOpen,
  reading,
  beforeRows,
  afterRows,
}: ColumnProps) {
  const t = useTranslations();
  const selectedRow = useRef<HTMLLIElement>(null);
  const entries = items.filter(({ kind }) => kind === "entry");
  const folders = items.filter(({ kind }) => kind === "folder");
  const foldersOnly = phone && root && entries.length === 0;
  const GroupHeading = root ? "h2" : "h3";
  const selectedIndex = entries.findIndex((entry) => entry.id === chosen);
  const selectedPage = Math.floor(selectedIndex / pageSize) + 1;
  const [pagesShown, setPagesShown] = useState(Math.max(1, selectedPage));
  if (selectedPage > pagesShown) setPagesShown(selectedPage);
  const visibleEntries = entries.slice(
    0,
    Math.max(pagesShown, selectedPage) * pageSize,
  );

  useLayoutEffect(() => {
    if (selectedPage > 1)
      selectedRow.current?.scrollIntoView({ block: "nearest" });
  }, [chosen, opened, selectedPage]);

  function move(event: KeyboardEvent<HTMLElement>) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
      return;
    if (!(event.target instanceof HTMLElement)) return;
    const rtl = getComputedStyle(event.currentTarget).direction === "rtl";
    if (
      !items.length &&
      event.target === event.currentTarget &&
      event.key === (rtl ? "ArrowRight" : "ArrowLeft") &&
      onBack
    ) {
      event.preventDefault();
      onBack();
      return;
    }
    if (!event.target.hasAttribute("data-trail-row")) return;
    const rows = Array.from(
      event.currentTarget.querySelectorAll<HTMLElement>(
        ":scope > section > ul > li > [data-trail-row], :scope > section > ul > li > h3 > [data-trail-row]",
      ),
    );
    const row = event.target;
    if (!rows.includes(row)) return;
    if (event.key === (rtl ? "ArrowRight" : "ArrowLeft")) {
      if (!onBack) return;
      event.preventDefault();
      onBack();
    } else if (event.key === (rtl ? "ArrowLeft" : "ArrowRight")) {
      event.preventDefault();
      if (!isOpen(row)) row.click();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next =
        rows[rows.indexOf(row) + (event.key === "ArrowDown" ? 1 : -1)];
      next?.focus();
      if (next && !next.hasAttribute("data-folder") && !isOpen(next))
        next.click();
    }
  }

  return (
    <nav
      className={styles.column}
      aria-label={root ? t("ui.knowledge.column.knowledgeFolders") : name}
      onKeyDown={move}
      data-column=""
      data-list-keys="[data-trail-row]"
      data-phone={phone || undefined}
      data-folders-only={foldersOnly || undefined}
      data-tight={tight || undefined}
      tabIndex={-1}
      data-trail-track={id}
    >
      {!root && !phone && <h2 className={styles.columnTitle}>{name}</h2>}
      {beforeRows}
      {[
        {
          group: "folders",
          rows: folders,
          label: t("ui.knowledge.column.folders"),
        },
        {
          group: "entries",
          rows: visibleEntries,
          label: t("ui.knowledge.column.entries"),
        },
      ].map(
        ({ group, rows, label }) =>
          rows.length > 0 && (
            <section key={group} aria-label={label}>
              {!(foldersOnly && group === "folders") && (
                <GroupHeading className={styles.groupTitle}>
                  {label}
                </GroupHeading>
              )}
              <ul className={styles.rows}>
                {rows.map((item, index) => {
                  const isEntry = item.kind === "entry";
                  const expanded =
                    phone && reading && isEntry
                      ? chosen === item.id
                      : undefined;
                  const previous = rows[index - 1];
                  const letter = firstLetter(item.name);
                  const showLetter =
                    letterHeadings &&
                    entries.length > pageSize &&
                    isEntry &&
                    (previous?.kind !== "entry" ||
                      firstLetter(previous.name) !== letter);
                  const row = (
                    <TrailRow
                      item={item}
                      phone={phone}
                      chosen={(!phone || !isEntry) && chosen === item.id}
                      expanded={expanded}
                      href={hrefFor?.(item)}
                      onOpen={(keyboard) => {
                        onOpen(item, keyboard);
                      }}
                    />
                  );
                  return (
                    <li
                      key={item.id}
                      ref={
                        isEntry && chosen === item.id ? selectedRow : undefined
                      }
                      data-open={expanded || undefined}
                    >
                      {showLetter && <p className={styles.letter}>{letter}</p>}
                      {phone && isEntry ? (
                        <h3 className={styles.rowHeading}>{row}</h3>
                      ) : (
                        row
                      )}
                      {expanded && reading}
                    </li>
                  );
                })}
              </ul>
            </section>
          ),
      )}
      {visibleEntries.length < entries.length && (
        <Button
          className={styles.showMore}
          variant="ghost"
          size={phone ? "touch" : "md"}
          onClick={() => {
            setPagesShown(pagesShown + 1);
          }}
        >
          {t("ui.knowledge.column.showMore")}
        </Button>
      )}
      {afterRows}
    </nav>
  );
}
