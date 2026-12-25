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
import { ChevronLeft, ChevronRight } from "lucide-react";
import { Children, useState, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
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
};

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
            {number(rows.length, { useGrouping: false })}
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
        children: (
          <>
            {columns != null && (
              <div aria-hidden="true" className={styles.columns}>
                {columns}
              </div>
            )}
            {groups.map((group) => (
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
