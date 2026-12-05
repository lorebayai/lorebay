import { Badge } from "@lorebay/ui/badge";
import { Button } from "@lorebay/ui/button";
import { Column, TrailRow, type TrailItem } from "@lorebay/ui/column";
import { coverColors } from "@lorebay/ui/cover";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { RowMark } from "@lorebay/ui/row-mark";
import { PathBar } from "@lorebay/ui/spine";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ChevronDown, ChevronRight, ChevronUp } from "lucide-react";
import { useState, type KeyboardEvent, type ReactNode } from "react";
import { followRouteLink } from "../../../../shell/route-navigation";
import {
  compareNames,
  countsFor,
  entryCount,
  listedEntries,
  totalReads,
  type Entry,
  type Folder,
  type KnowledgeOrder,
} from "./model";
import styles from "./knowledge-view.module.css";

export interface ColumnOptions {
  canReview: boolean;
  canSeeProposed: boolean;
  activity: boolean;
  asOf?: string;
  availableEntries: ReadonlySet<string>;
}

export function trailEntry(
  item: Entry,
  options: ColumnOptions,
): Extract<TrailItem, { kind: "entry" }> {
  return {
    kind: "entry",
    id: item.id,
    name: item.name,
    proposed: item.proposed,
    counts: countsFor(
      item,
      options.canReview,
      options.activity,
      options.asOf,
      options.availableEntries,
    ),
  };
}

export function knowledgeItems(
  folder: Folder,
  depth: number,
  options: ColumnOptions,
  order: KnowledgeOrder,
  selectedEntryId?: string,
) {
  const children = [...folder.folders].sort(
    (a, b) =>
      Number(b.id === "rules") - Number(a.id === "rules") || compareNames(a, b),
  );
  const projectedRules =
    depth === 0
      ? new Set(
          folder.folders
            .find(({ id }) => id === "rules")
            ?.entries.map(({ id }) => id),
        )
      : new Set<string>();
  const entries = listedEntries(folder, options.canSeeProposed)
    .filter(({ id }) => !projectedRules.has(id) || selectedEntryId === id)
    .map((item) => trailEntry(item, options));
  const byId = new Map(folder.entries.map((item) => [item.id, item]));
  const date = (item: Entry) =>
    Date.parse(item.changedAt ?? item.approver?.isoDate ?? "") || 0;
  const attention = ({ counts }: TrailItem) =>
    counts.review ? 3 : counts.fix ? 2 : counts.new ? 1 : 0;
  const score = (item: TrailItem) => {
    const record = byId.get(item.id);
    if (!record) return 0;
    if (order === "attention") return attention(item);
    if (order === "recent") return date(record);
    return order === "reads" ? totalReads(record) : 0;
  };
  entries.sort((a, b) => score(b) - score(a) || compareNames(a, b));
  const folders = children.map(
    (child): Extract<TrailItem, { kind: "folder" }> => ({
      kind: "folder",
      id: child.id,
      name: child.name,
      hue: child.hue,
      total: entryCount(child),
      counts: countsFor(
        child,
        options.canReview,
        options.activity,
        options.asOf,
        options.availableEntries,
      ),
    }),
  );

  return { folders, entries };
}

export function KnowledgePaper({ proposed }: { proposed?: boolean }) {
  return (
    <>
      <svg
        className={styles.knowledgePaper}
        viewBox="0 0 14 18"
        aria-hidden="true"
        data-proposed={proposed || undefined}
      >
        <path d="M1.5 1h7l4 4v12h-11z" />
        <path d="M4 9h6M4 12.5h4" />
      </svg>
      {proposed && <VisuallyHidden>Proposed entry</VisuallyHidden>}
    </>
  );
}

export function KnowledgeRowLink({
  item,
  href,
  phone,
  current,
  expanded,
  onOpen,
}: {
  item: TrailItem;
  href?: string;
  phone?: boolean;
  current?: boolean;
  expanded?: boolean;
  onOpen: (keyboard: boolean) => void;
}) {
  const folder = item.kind === "folder";
  const moved = folder ? ChevronRight : expanded ? ChevronUp : ChevronDown;
  const marked = Object.values(item.counts).some((count) => count > 0);
  const attributes = {
    className: styles.nativeRow,
    "data-phone": phone || undefined,
    "data-marked": marked || undefined,
    "aria-current": current || undefined,
  };
  const content = (
    <>
      {folder ? (
        <i
          aria-hidden="true"
          className={[styles.nativeBook, coverColors(item.hue)].join(" ")}
        />
      ) : (
        <KnowledgePaper proposed={item.proposed} />
      )}
      <span className={styles.nativeName}>
        {item.name}
        {folder && (
          <Badge
            className={styles.nativeTotal}
            variant="total"
            count={item.total}
          />
        )}
      </span>
      {marked && (
        <span className={styles.nativeMark}>
          <RowMark counts={item.counts} />
        </span>
      )}
      {(folder || expanded !== undefined) && (
        <Icon className={styles.nativeChevron} icon={moved} />
      )}
    </>
  );
  return href ? (
    <Link
      variant="inline"
      {...attributes}
      href={href}
      data-trail-row=""
      data-row-id={item.id}
      data-folder={folder || undefined}
      aria-expanded={expanded}
      onClick={(event) => {
        followRouteLink(event, href, () => {
          onOpen(event.detail === 0);
        });
      }}
    >
      {content}
    </Link>
  ) : (
    <span {...attributes}>{content}</span>
  );
}

type LinkedColumnProps = Parameters<typeof Column>[0] & {
  hrefFor: (item: TrailItem) => string | undefined;
};

const pageSize = 60;

function firstLetter(value: string) {
  return Array.from(value)[0]?.toLocaleUpperCase();
}

function LinkedKnowledgeColumn({
  id,
  name,
  items,
  root,
  chosen,
  phone,
  tight,
  letterHeadings,
  onBack,
  onOpen,
  reading,
  beforeRows,
  afterRows,
  hrefFor,
}: LinkedColumnProps) {
  const [paging, setPaging] = useState<{ forEntry?: string; page: number }>();
  const entries = items.filter(({ kind }) => kind === "entry");
  const folders = items.filter(({ kind }) => kind === "folder");
  const chosenIndex = entries.findIndex(({ id }) => id === chosen);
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
      !(event.target instanceof HTMLElement) ||
      !event.target.hasAttribute("data-trail-row")
    )
      return;
    const rows = Array.from(
      event.currentTarget.querySelectorAll<HTMLElement>(
        ":scope > ul > li > [data-trail-row], :scope > ul > li > h2 > [data-trail-row]",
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
      )
        next.click();
    }
  }

  return (
    <nav
      className={styles.linkedColumn}
      aria-label={root ? "Knowledge folders" : name}
      onKeyDown={move}
      data-column=""
      data-phone={phone || undefined}
      data-tight={tight || undefined}
      tabIndex={-1}
      data-trail-track={id}
    >
      {!root && !phone && <h2 className={styles.linkedColumnTitle}>{name}</h2>}
      {beforeRows}
      <ul
        className={styles.linkedRows}
        data-has-path={Boolean(beforeRows) || undefined}
      >
        {visible.map((item, index) => {
          const isEntry = item.kind === "entry";
          const expanded = phone && isEntry ? chosen === item.id : undefined;
          const current = (!phone || !isEntry) && chosen === item.id;
          const previous = visible[index - 1];
          const letter = firstLetter(item.name);
          const showLetter =
            letterHeadings &&
            pages > 1 &&
            isEntry &&
            (previous?.kind !== "entry" ||
              firstLetter(previous.name) !== letter);
          const select = (keyboard: boolean) => {
            onOpen(item, keyboard);
          };
          const row =
            isEntry || (root && item.id === "rules") ? (
              <KnowledgeRowLink
                item={item}
                phone={phone}
                current={current}
                expanded={expanded}
                href={hrefFor(item)}
                onOpen={select}
              />
            ) : (
              <TrailRow
                item={item}
                phone={phone}
                chosen={current}
                onOpen={select}
              />
            );
          return (
            <li key={item.id} data-open={expanded || undefined}>
              {showLetter && <p className={styles.linkedLetter}>{letter}</p>}
              {phone && isEntry ? (
                <h2 className={styles.linkedRowHeading}>{row}</h2>
              ) : (
                row
              )}
              {expanded && reading}
            </li>
          );
        })}
      </ul>
      {pages > 1 && (
        <div className={styles.linkedPaging} aria-label="Entry pages">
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

export function KnowledgeColumn({
  folder,
  depth,
  path,
  levels,
  entry,
  options,
  tight,
  order = "name",
  phone,
  onStep,
  onOpen,
  reading,
  limit,
  rowHref,
}: {
  folder: Folder;
  depth: number;
  path: readonly string[];
  levels: readonly Folder[];
  entry?: Entry;
  options: ColumnOptions;
  tight: boolean;
  order?: KnowledgeOrder;
  phone?: boolean;
  onStep: (depth: number, keyboard?: boolean) => void;
  onOpen: (
    folder: Folder,
    depth: number,
    item: TrailItem,
    keyboard: boolean,
  ) => void;
  reading?: ReactNode;
  limit?: ReactNode;
  rowHref?: (
    folder: Folder,
    depth: number,
    item: TrailItem,
  ) => string | undefined;
}) {
  const atEnd = depth === path.length;
  const { folders, entries } = knowledgeItems(
    folder,
    depth,
    options,
    order,
    atEnd ? entry?.id : undefined,
  );
  const column = {
    root: depth === 0,
    id: folder.id,
    name: folder.name,
    items: [...folders, ...entries],
    letterHeadings: order === "name",
    tight,
    phone,
    chosen: path[depth] ?? (atEnd ? entry?.id : undefined),
    onBack:
      depth || (atEnd && entry)
        ? () => {
            onStep(Math.max(0, depth - 1), true);
          }
        : undefined,
    onOpen: (item: TrailItem, keyboard: boolean) => {
      onOpen(folder, depth, item, keyboard);
    },
    reading: phone ? reading : undefined,
    beforeRows:
      phone && depth > 0 ? (
        <>
          <PathBar levels={levels} count={entryCount(folder)} onStep={onStep} />
          {limit}
        </>
      ) : (
        limit
      ),
    afterRows:
      phone && !entries.length && !folders.length ? (
        <p className={styles.note}>This folder is empty.</p>
      ) : undefined,
  };
  return rowHref ? (
    <LinkedKnowledgeColumn
      {...column}
      hrefFor={(item) => rowHref(folder, depth, item)}
    />
  ) : (
    <Column {...column} />
  );
}
