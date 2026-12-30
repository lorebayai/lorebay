"use client";

import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronDown, ChevronLeft, ChevronRight } from "lucide-react";
import { Children, useState, type MouseEvent, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { Badge } from "../../primitives/badge";
import { partClassName } from "../../styles/part-class-name";
import styles from "./grouped-list.module.css";

const visibleRowCount = 3;
const headingTags = { 2: "h2", 3: "h3", 4: "h4", 5: "h5", 6: "h6" } as const;

export type GroupedListGroup = {
  id: string;
  title: ReactNode;
  /** Rows in display order. Give element slots stable keys. */
  rows: readonly ReactNode[];
  defaultOpen?: boolean;
  collapsedSummary?: ReactNode;
  disabled?: boolean;
  /** Sheet variant: whether the heading folds its rows. Defaults to true when `defaultOpen` is false. */
  collapsible?: boolean;
  /** Sheet variant: orange attention badge beside the heading (for example "3" or "100+"). */
  badgeCount?: string | number;
  /** Sheet variant: sunken 36px group band or flat closed disclosure line. */
  band?: "header" | "closed";
  /** Explicit task count separate from trailing control nodes in `footer`. */
  /** Pass `null` to omit the count on a closed disclosure row (e.g. past-7-day unopened items). */
  count?: number | null;
  /** Rendered after the rows without being counted as a row or folded behind overflow. */
  footer?: ReactNode;
  /** Keeps the group mounted when zero loaded rows match but a continuation/retry footer exists. */
  showWhenEmpty?: boolean;
};

export interface GroupedListLabels {
  /** Summarizes the hidden rows, given their formatted count. */
  more: (count: string) => string;
  /** Summarizes the shown overflow rows, given their formatted count. */
  moreShown: (count: string) => string;
  showAll: string;
  showFewer: string;
}

export type GroupedListProps = Omit<PartProps<"div">, "children"> & {
  groups: readonly GroupedListGroup[];
  /** Visual column labels displayed when the list has room. */
  columns?: ReactNode;
  headingLevel?: 2 | 3 | 4 | 5 | 6;
  labels?: Partial<GroupedListLabels>;
  variant?: "default" | "sheet";
  phone?: boolean;
};

export type GroupedListRowProps = {
  mark?: ReactNode;
  title: ReactNode;
  /** Optional facts shown on desktop before the reason; dropped from the end when narrow. */
  facts?: readonly ReactNode[];
  /** Non-hideable reason and wait age kept at the end of the row. */
  reason?: ReactNode;
  /** Trailing 24px agent square or person face (omitted on phone). */
  trailing?: ReactNode;
  href?: string;
  onOpen?: () => void;
  selected?: boolean;
  kept?: boolean;
  phone?: boolean;
  layout?: "default" | "fit";
  className?: string;
  "aria-label"?: string;
  "data-row-id"?: string;
};

export function GroupedListRow({
  mark,
  title,
  facts,
  reason,
  trailing,
  href,
  onOpen,
  selected,
  kept,
  phone,
  layout,
  className,
  "aria-label": ariaLabel,
  "data-row-id": dataRowId,
}: GroupedListRowProps) {
  const showFacts = !phone && facts && facts.length > 0;
  const content = (
    <>
      {mark != null && <span className={styles.rowMark}>{mark}</span>}
      <span className={styles.rowTitle}>{title}</span>
      {showFacts && (
        <span className={styles.rowFacts}>
          {facts.map((fact, index) => (
            <span key={index} className={styles.rowFact}>
              {fact}
            </span>
          ))}
        </span>
      )}
      {reason != null && <span className={styles.rowReason}>{reason}</span>}
      {!phone && trailing != null && (
        <span className={styles.rowTrailing}>{trailing}</span>
      )}
    </>
  );
  const shared = {
    className: partClassName(styles.sheetRow, className),
    "data-phone": phone || undefined,
    "data-layout": layout === "fit" ? "fit" : undefined,
    "data-selected": selected || undefined,
    "data-kept": kept || undefined,
    "data-row-id": dataRowId,
    "aria-label": ariaLabel,
    "aria-current": selected ? ("true" as const) : undefined,
  };

  if (href) {
    return (
      <a
        {...shared}
        href={href}
        onClick={(event: MouseEvent<HTMLAnchorElement>) => {
          if (
            !onOpen ||
            event.defaultPrevented ||
            event.button !== 0 ||
            event.metaKey ||
            event.ctrlKey ||
            event.shiftKey ||
            event.altKey
          ) {
            return;
          }
          event.preventDefault();
          onOpen();
        }}
      >
        {content}
      </a>
    );
  }
  if (onOpen) {
    return (
      <button {...shared} type="button" onClick={onOpen}>
        {content}
      </button>
    );
  }
  return <div {...shared}>{content}</div>;
}

function Rows({ rows }: { rows: readonly ReactNode[] }) {
  return (
    <ul className={styles.rows} role="list">
      {Children.map(rows, (row) => (
        <li className={styles.row}>{row}</li>
      ))}
    </ul>
  );
}

function OverflowRows({
  rows,
  open,
  onOpenChange,
  labels,
}: {
  rows: readonly ReactNode[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  labels?: Partial<GroupedListLabels>;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const count = number(rows.length, { useGrouping: false });
  const moreText = labels?.more
    ? labels.more(count)
    : t("ui.patterns.groupedList.more", {
        count: rows.length,
        formatted: count,
      });
  const moreShownText = labels?.moreShown
    ? labels.moreShown(count)
    : t("ui.patterns.groupedList.moreShown", {
        count: rows.length,
        formatted: count,
      });
  const showAllText = labels?.showAll ?? t("ui.patterns.groupedList.showAll");
  const showFewerText =
    labels?.showFewer ?? t("ui.patterns.groupedList.showFewer");
  return (
    <Collapsible open={open} onOpenChange={onOpenChange}>
      <div className={styles.more}>
        <span>{open ? moreShownText : moreText}</span>
        <CollapsibleTrigger className={styles.moreTrigger}>
          {open ? showFewerText : showAllText}
          <Icon
            icon={open ? ChevronLeft : ChevronRight}
            className={styles.moreIcon}
          />
        </CollapsibleTrigger>
      </div>
      <CollapsiblePanel
        keepMounted
        className={styles.panel}
        inert={!open}
        aria-hidden={!open || undefined}
      >
        <Rows rows={rows} />
      </CollapsiblePanel>
    </Collapsible>
  );
}

function SheetGroup({
  group,
  headingLevel,
  phone,
}: {
  group: GroupedListGroup;
  headingLevel: NonNullable<GroupedListProps["headingLevel"]>;
  phone?: boolean;
}) {
  const { number } = useFormats();
  const {
    title,
    defaultOpen = true,
    disabled,
    badgeCount,
    band = defaultOpen ? "header" : "closed",
    count,
    footer,
    showWhenEmpty,
  } = group;
  const collapsible = group.collapsible ?? !defaultOpen;
  const rows = Children.toArray(group.rows);
  const [open, setOpen] = useState(defaultOpen);
  const Heading = headingTags[headingLevel];

  if (rows.length === 0 && !showWhenEmpty && !footer) return null;

  const displayedCount =
    count === null
      ? undefined
      : count !== undefined
        ? number(count, { useGrouping: false })
        : band === "closed"
          ? number(rows.length, { useGrouping: false })
          : undefined;

  if (!collapsible) {
    return (
      <section className={styles.sheetGroup} data-band={band}>
        <Heading
          className={styles.sheetHeading}
          data-band={band}
          data-phone={phone || undefined}
        >
          <span className={styles.sheetHeadingInner}>
            <span className={styles.title}>{title}</span>
            {badgeCount !== undefined && (
              <Badge variant="count" size="sm">
                {String(badgeCount)}
              </Badge>
            )}
            {badgeCount === undefined && displayedCount !== undefined && (
              <span className={styles.count}>{displayedCount}</span>
            )}
          </span>
        </Heading>
        {rows.length > 0 && <Rows rows={rows} />}
        {footer != null && <div className={styles.sheetFooter}>{footer}</div>}
      </section>
    );
  }

  return (
    <Collapsible
      className={styles.sheetGroup}
      data-band={band}
      data-open={open || undefined}
      open={open}
      onOpenChange={setOpen}
      disabled={disabled}
    >
      <Heading
        className={styles.sheetHeading}
        data-band={band}
        data-phone={phone || undefined}
      >
        <CollapsibleTrigger
          className={styles.sheetTrigger}
          data-band={band}
          data-phone={phone || undefined}
        >
          <span className={styles.title}>{title}</span>
          {badgeCount !== undefined && (
            <Badge variant="count" size="sm">
              {String(badgeCount)}
            </Badge>
          )}
          {badgeCount === undefined && displayedCount !== undefined && (
            <span className={styles.count}>{displayedCount}</span>
          )}
          <Icon icon={ChevronDown} className={styles.sheetChevron} />
        </CollapsibleTrigger>
      </Heading>
      <CollapsiblePanel
        keepMounted
        className={styles.panel}
        inert={!open}
        aria-hidden={!open || undefined}
      >
        {rows.length > 0 && <Rows rows={rows} />}
        {footer != null && <div className={styles.sheetFooter}>{footer}</div>}
      </CollapsiblePanel>
    </Collapsible>
  );
}

function Group({
  group,
  headingLevel,
  labels,
}: {
  group: GroupedListGroup;
  headingLevel: NonNullable<GroupedListProps["headingLevel"]>;
  labels: Partial<GroupedListLabels> | undefined;
}) {
  const { number } = useFormats();
  const { title, defaultOpen = true, disabled, collapsedSummary } = group;
  const rows = Children.toArray(group.rows);
  const [open, setOpen] = useState(defaultOpen);
  const [overflowOpen, setOverflowOpen] = useState(false);
  const Heading = headingTags[headingLevel];

  if (rows.length === 0) return null;

  const excess = rows.slice(visibleRowCount);
  return (
    <Collapsible
      className={styles.group}
      open={open}
      onOpenChange={setOpen}
      disabled={disabled}
    >
      <Heading className={styles.heading}>
        <CollapsibleTrigger className={styles.trigger}>
          <Icon icon={ChevronRight} className={styles.chevron} />
          <span className={styles.title}>{title}</span>
          <span className={styles.count}>
            {number(group.count ?? rows.length, { useGrouping: false })}
          </span>
          {collapsedSummary && (
            <span className={styles.summary}>{collapsedSummary}</span>
          )}
        </CollapsibleTrigger>
      </Heading>
      <CollapsiblePanel
        keepMounted
        className={styles.panel}
        inert={!open}
        aria-hidden={!open || undefined}
      >
        <Rows rows={rows.slice(0, visibleRowCount)} />
        {excess.length > 0 && (
          <OverflowRows
            rows={excess}
            open={overflowOpen}
            onOpenChange={setOverflowOpen}
            labels={labels}
          />
        )}
      </CollapsiblePanel>
    </Collapsible>
  );
}

export function GroupedList({
  groups,
  columns,
  headingLevel = 4,
  labels,
  variant = "default",
  phone,
  render,
  className,
  ...props
}: GroupedListProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.list, className),
        "data-with-columns": columns != null ? "" : undefined,
        "data-variant": variant,
        "data-phone": phone || undefined,
        children: (
          <>
            {columns != null && (
              <div aria-hidden="true" className={styles.columns}>
                {columns}
              </div>
            )}
            {variant === "sheet"
              ? groups.map((group) => (
                  <SheetGroup
                    key={group.id}
                    group={group}
                    headingLevel={headingLevel}
                    phone={phone}
                  />
                ))
              : groups.map((group) => (
                  <Group
                    key={group.id}
                    group={group}
                    headingLevel={headingLevel}
                    labels={labels}
                  />
                ))}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
