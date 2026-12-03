"use client";

import { Unlink } from "lucide-react";
import { useState } from "react";
import { Icon } from "../../../icon";
import {
  BarList,
  barListTable,
  type BarListRow,
} from "../../../patterns/bar-list";
import { CountStrip } from "../../../patterns/count-strip";
import { Figure } from "../../../patterns/figure";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Tag } from "../../../primitives/tag";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import styles from "./cant-open.module.css";

const orders = [
  { value: "backing-a-check-first", label: "Backing a check first" },
  { value: "by-source", label: "By source" },
] as const;

const rowLimit = { S: 3, M: 5, L: 8, phone: 1 };
const heading = "Can't open";
const sourceFigureName = "Links someone can't open, by source";
const dateFormat = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const numberFormat = new Intl.NumberFormat("en-US");
const sourceOrder = new Intl.Collator("en-US");

export type CantOpenOrder = (typeof orders)[number]["value"];

export interface CantOpenPerson {
  name: string;
  initials: string;
  avatarSrc?: string;
}

export interface CantOpenCheckRef {
  goalId: string;
  checkId: string;
  key: string;
}

export type CantOpenLink = {
  id: string;
  spaceId: string;
  name: string;
  source: string;
  /** ISO calendar date of the access report or observation. */
  date: string;
  backingCheck?: CantOpenCheckRef;
} & (
  | {
      access: "reported";
      reporter?: CantOpenPerson;
      contact?: CantOpenPerson;
    }
  | { access: "unknown" }
);

export type CantOpenProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "seeAll" | "footer" | "loadingPlaceholder"
> & {
  /** Links and optional report metadata already filtered for the reader. */
  links: readonly CantOpenLink[];
  spaceId?: string;
  /** Saved Space IDs independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  order?: CantOpenOrder;
  defaultOrder?: CantOpenOrder;
  onOrderChange?: (order: CantOpenOrder) => void;
  seeAll?:
    | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
    | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;
};

function compareRecency(a: CantOpenLink, b: CantOpenLink) {
  if (a.date === b.date) return 0;
  return a.date > b.date ? -1 : 1;
}

function groupBySource(links: readonly CantOpenLink[]) {
  const groups = new Map<string, CantOpenLink[]>();
  for (const link of links) {
    const entries = groups.get(link.source);
    if (entries) entries.push(link);
    else groups.set(link.source, [link]);
  }
  return Array.from(groups);
}

function PersonName({
  person,
  detailed,
}: {
  person: CantOpenPerson;
  detailed: boolean;
}) {
  const firstName = person.name.trim().split(/\s+/u)[0];
  return (
    <span title={person.name}>
      <span aria-hidden="true">
        {detailed && (
          <Avatar size="xs" className={styles.avatar}>
            {person.avatarSrc && <AvatarImage src={person.avatarSrc} alt="" />}
            <AvatarFallback>{person.initials}</AvatarFallback>
          </Avatar>
        )}
        {firstName}
      </span>
      <VisuallyHidden>{person.name}</VisuallyHidden>
    </span>
  );
}

function LinkRow({
  link,
  detailed,
  grouped,
}: {
  link: CantOpenLink;
  detailed: boolean;
  grouped: boolean;
}) {
  const date = new Date(link.date);
  const label = Number.isNaN(date.getTime())
    ? link.date
    : dateFormat.format(date);
  const report =
    link.access === "unknown" ? (
      "Access unknown"
    ) : link.reporter ? (
      <>
        <PersonName person={link.reporter} detailed={detailed} /> can't open
        this
      </>
    ) : (
      "Someone can't open this"
    );

  return (
    <li className={styles.row}>
      <span className={styles.mark}>
        <Icon icon={Unlink} size="sm" />
      </span>
      <div className={styles.rowBody}>
        <p className={styles.name} title={link.name}>
          {link.name}
        </p>
        <p className={styles.metadata}>
          {!grouped && <span>{link.source}</span>}
          <span>{report}</span>
          <time dateTime={link.date}>{label}</time>
          {link.access === "reported" && link.contact && (
            <span>
              ask <PersonName person={link.contact} detailed={detailed} />
            </span>
          )}
        </p>
      </div>
      {detailed && link.backingCheck && (
        <Tag
          className={styles.checkTag}
        >{`Backs ${link.backingCheck.key}`}</Tag>
      )}
    </li>
  );
}

function LinkList({
  links,
  detailed,
  source,
}: {
  links: readonly CantOpenLink[];
  detailed: boolean;
  source?: string;
}) {
  return (
    <ul
      className={styles.rows}
      role="list"
      aria-label={source ?? "Links with access issues"}
    >
      {links.map((link) => (
        <LinkRow
          key={link.id}
          link={link}
          detailed={detailed}
          grouped={source !== undefined}
        />
      ))}
    </ul>
  );
}

function AccessSummary({
  links,
  phone,
}: {
  links: readonly CantOpenLink[];
  phone: boolean;
}) {
  const reported = links.filter(({ access }) => access === "reported").length;
  const backing = links.filter(
    ({ backingCheck }) => backingCheck !== undefined,
  ).length;
  return (
    <CountStrip
      name="Links someone can't open"
      variant={phone ? "words" : "thin"}
      by="state"
      items={[
        { id: "reported", label: "reported", count: reported, tone: "danger" },
        {
          id: "unknown",
          label: "access unknown",
          count: links.length - reported,
          tone: "neutral",
        },
        {
          id: "backing",
          label: backing === 1 ? "backs a check" : "back a check",
          count: backing,
          loud: true,
          segment: false,
        },
      ]}
    />
  );
}

function SourceFigure({ links }: { links: readonly CantOpenLink[] }) {
  const rows: BarListRow[] = groupBySource(links)
    .map(([source, entries]) => {
      const reported = entries.filter(
        ({ access }) => access === "reported",
      ).length;
      return {
        id: source,
        label: source,
        value: entries.length,
        segments: [
          { id: "reported", label: "reported", value: reported },
          {
            id: "unknown",
            label: "access unknown",
            value: entries.length - reported,
          },
        ],
      };
    })
    .sort((a, b) => b.value - a.value);
  const largest = rows[0];
  if (!largest) return null;

  return (
    <Figure
      name={sourceFigureName}
      takeaway={`${largest.label} has the most, ${numberFormat.format(largest.value ?? 0)}.`}
      table={barListTable(rows, {
        caption: sourceFigureName,
        rowColumn: "Source",
        valueColumn: "Links",
      })}
    >
      <BarList name="By source" rows={rows} />
    </Figure>
  );
}

export function CantOpen({
  links,
  spaceId,
  scopeIds,
  order,
  defaultOrder = "backing-a-check-first",
  onOrderChange,
  seeAll,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: CantOpenProps) {
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const boardOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = order ?? boardOrder?.value ?? localOrder;
  const scopedLinks = links
    .filter((link) =>
      spaceId === undefined
        ? !scopeIds?.length || scopeIds.includes(link.spaceId)
        : link.spaceId === spaceId,
    )
    .sort(
      (a, b) =>
        (activeOrder === "by-source"
          ? sourceOrder.compare(a.source, b.source)
          : 0) ||
        Number(b.backingCheck !== undefined) -
          Number(a.backingCheck !== undefined) ||
        compareRecency(a, b),
    );

  const emptyMessage =
    state?.kind === "empty"
      ? (state.message ?? "No links reported")
      : "No links reported";
  const emptyContent = (
    <div className={styles.empty}>
      <span className={cx(styles.mark, styles.draft)} aria-hidden="true" />
      <p>{emptyMessage}</p>
    </div>
  );
  const frameState =
    state?.kind === "empty"
      ? { content: emptyContent, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : scopedLinks.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, content: emptyContent }
          : state;
  const showRows =
    scopedLinks.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const visibleLinks = scopedLinks.slice(0, rowLimit[size]);
  const groups =
    size === "L"
      ? groupBySource(visibleLinks).sort(([a], [b]) =>
          sourceOrder.compare(a, b),
        )
      : [];

  return (
    <WidgetFrame
      {...frameProps}
      className={cx(styles.frame, className)}
      cardClassName={cx(styles.card, cardClassName)}
      title={heading}
      icon={Unlink}
      size={size}
      state={frameState}
      seeAll={
        showRows && seeAll
          ? {
              ...seeAll,
              label: `See all ${numberFormat.format(scopedLinks.length)} in Files`,
            }
          : undefined
      }
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: orders,
          onChange(value) {
            const next = orders.find((option) => option.value === value)?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
    >
      {frameState?.kind === "stale" && !showRows && emptyContent}
      {showRows && (
        <div className={styles.body} data-size={size}>
          <div className={styles.main}>
            <AccessSummary links={scopedLinks} phone={size === "phone"} />
            {size === "L" ? (
              <div className={styles.groups}>
                {groups.map(([source, entries]) => (
                  <div className={styles.sourceGroup} key={source}>
                    <p className={styles.source}>{source}</p>
                    <LinkList links={entries} source={source} detailed />
                  </div>
                ))}
              </div>
            ) : (
              <LinkList links={visibleLinks} detailed={size === "M"} />
            )}
          </div>
          {size === "L" && <SourceFigure links={scopedLinks} />}
        </div>
      )}
    </WidgetFrame>
  );
}
