"use client";

import { personFirstName } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { Unlink } from "lucide-react";
import { useState } from "react";
import { useFormats } from "../../../format";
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

const orderValues = ["backing-a-check-first", "by-source"] as const;

const rowLimit = { S: 3, M: 5, L: 8, phone: 1 };

export type CantOpenOrder = (typeof orderValues)[number];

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
  const firstName = personFirstName(person.name);
  return (
    <span title={person.name}>
      <span aria-hidden="true">
        {detailed && (
          <Avatar size="xs" className={styles.avatar}>
            {person.avatarSrc && <AvatarImage src={person.avatarSrc} alt="" />}
            <AvatarFallback>{person.initials}</AvatarFallback>
          </Avatar>
        )}
        <bdi>{firstName}</bdi>
      </span>
      <VisuallyHidden>
        <bdi>{person.name}</bdi>
      </VisuallyHidden>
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
  const t = useTranslations();
  const format = useFormats();
  const date = new Date(link.date);
  const label = Number.isNaN(date.getTime())
    ? link.date
    : format.monthDay(link.date);
  const { reporter, contact } =
    link.access === "reported"
      ? link
      : { reporter: undefined, contact: undefined };
  const report =
    link.access === "unknown"
      ? t("ui.fileWidgets.cantOpen.accessUnknownSentence")
      : reporter
        ? t.rich("ui.fileWidgets.cantOpen.personCantOpen", {
            person: () => <PersonName person={reporter} detailed={detailed} />,
          })
        : t("ui.fileWidgets.cantOpen.someoneCantOpen");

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
          {contact && (
            <span>
              {t.rich("ui.fileWidgets.cantOpen.askPerson", {
                person: () => (
                  <PersonName person={contact} detailed={detailed} />
                ),
              })}
            </span>
          )}
        </p>
      </div>
      {detailed && link.backingCheck && (
        <Tag className={styles.checkTag}>
          {t("ui.fileWidgets.cantOpen.backsCheck", {
            key: link.backingCheck.key,
          })}
        </Tag>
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
  const t = useTranslations();
  return (
    <ul
      className={styles.rows}
      role="list"
      aria-label={source ?? t("ui.fileWidgets.cantOpen.linksWithAccessIssues")}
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
  const t = useTranslations();
  const reported = links.filter(({ access }) => access === "reported").length;
  const backing = links.filter(
    ({ backingCheck }) => backingCheck !== undefined,
  ).length;
  return (
    <CountStrip
      name={t("ui.fileWidgets.cantOpen.summaryName")}
      variant={phone ? "words" : "thin"}
      by="state"
      items={[
        {
          id: "reported",
          label: t("ui.fileWidgets.cantOpen.reported"),
          count: reported,
          tone: "danger",
        },
        {
          id: "unknown",
          label: t("ui.fileWidgets.cantOpen.accessUnknown"),
          count: links.length - reported,
          tone: "neutral",
        },
        {
          id: "backing",
          label: t("ui.fileWidgets.cantOpen.backingCheck", { count: backing }),
          count: backing,
          loud: true,
          segment: false,
        },
      ]}
    />
  );
}

function SourceFigure({ links }: { links: readonly CantOpenLink[] }) {
  const t = useTranslations();
  const format = useFormats();
  const sourceFigureName = t("ui.fileWidgets.cantOpen.sourceFigureName");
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
          {
            id: "reported",
            label: t("ui.fileWidgets.cantOpen.reported"),
            value: reported,
          },
          {
            id: "unknown",
            label: t("ui.fileWidgets.cantOpen.accessUnknown"),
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
      takeaway={t.rich("ui.fileWidgets.cantOpen.sourceTakeaway", {
        source: largest.label,
        count: format.number(largest.value ?? 0),
        v: (chunks) => <bdi>{chunks}</bdi>,
      })}
      table={barListTable(t, rows, {
        caption: sourceFigureName,
        rowColumn: t("ui.fileWidgets.cantOpen.sourceColumn"),
        valueColumn: t("ui.fileWidgets.cantOpen.linksColumn"),
      })}
    >
      <BarList name={t("ui.fileWidgets.cantOpen.orderBySource")} rows={rows} />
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
  const t = useTranslations();
  const format = useFormats();
  const heading = t("ui.fileWidgets.cantOpen.title");
  const orders = [
    {
      value: orderValues[0],
      label: t("ui.fileWidgets.cantOpen.orderBackingCheckFirst"),
    },
    {
      value: orderValues[1],
      label: t("ui.fileWidgets.cantOpen.orderBySource"),
    },
  ] as const;
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const boardOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const scopedLinks = links
    .filter((link) =>
      spaceId === undefined
        ? !scopeIds?.length || scopeIds.includes(link.spaceId)
        : link.spaceId === spaceId,
    )
    .sort(
      (a, b) =>
        (activeOrder === "by-source"
          ? format.compare(a.source, b.source)
          : 0) ||
        Number(b.backingCheck !== undefined) -
          Number(a.backingCheck !== undefined) ||
        compareRecency(a, b),
    );

  const defaultEmpty = t("ui.fileWidgets.cantOpen.empty");
  const emptyMessage =
    state?.kind === "empty" ? (state.message ?? defaultEmpty) : defaultEmpty;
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
  const groups = size === "L" ? groupBySource(visibleLinks) : [];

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
              label: t("ui.fileWidgets.cantOpen.seeAll", {
                count: format.number(scopedLinks.length),
              }),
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
