"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { BookOpen, Flag } from "lucide-react";
import { useState } from "react";
import { Icon } from "../../../icon";
import {
  AgeHistogram,
  ageHistogramTable,
  ageHistogramWords,
  type AgeHistogramCounts,
} from "../../../patterns/age-histogram";
import {
  BarList,
  barListTable,
  type BarListRow,
} from "../../../patterns/bar-list";
import { BarSeries, type BarSeriesPoint } from "../../../patterns/bar-series";
import { CountStrip } from "../../../patterns/count-strip";
import { Figure } from "../../../patterns/figure";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { cx } from "../../../styles/cx";
import { StatusLabel } from "../../shared/status-label";
import styles from "./knowledge-health.module.css";

export type KnowledgeOverviewSummaryProps = {
  entries: number;
  toFix: number;
  readTotal: number;
  reads: readonly BarSeriesPoint[];
};

export function KnowledgeOverviewSummary({
  entries,
  toFix,
  readTotal,
  reads,
}: KnowledgeOverviewSummaryProps) {
  return (
    <div className={styles.overviewStats}>
      <p>
        <strong>{entries}</strong>
        <span>Entries</span>
      </p>
      <p>
        <strong>{toFix}</strong>
        <span>To fix</span>
      </p>
      <div className={styles.overviewReads}>
        <p>
          <strong>{readTotal}</strong>
          <span>Agent reads, 14 days</span>
        </p>
        <BarSeries
          name={`Agent reads over 14 days, ${String(readTotal)} total`}
          points={reads}
          unit="count"
          height={37}
          values="none"
          latestLabel=""
          ticks="none"
        />
      </div>
    </div>
  );
}

const title = "Knowledge health";
const orders = [
  { value: "most-flags", label: "Most flags" },
  { value: "alphabetical", label: "A–Z" },
] as const;
const coreFlags = [
  { id: "changesWaiting", name: "Change waiting", plural: "changes waiting" },
  { id: "brokenLinks", name: "Broken link", plural: "broken links" },
  {
    id: "reviewDatesPassed",
    name: "Review date passed",
    plural: "review dates passed",
  },
] as const;
const driftFlags = [
  {
    id: "changedSinceMarkedUpToDate",
    label: "changed since marked up to date",
  },
  { id: "orphaned", label: "orphaned" },
  { id: "unused", label: "unused" },
] as const;
const number = new Intl.NumberFormat("en-US");

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type KnowledgeHealthOrder = (typeof orders)[number]["value"];

export type KnowledgeHealthCoreCounts = Readonly<
  Record<(typeof coreFlags)[number]["id"], number>
>;

export type KnowledgeHealthDriftCounts = Readonly<
  Record<(typeof driftFlags)[number]["id"], number>
>;

export type KnowledgeHealthFolder = {
  id: string;
  name: string;
  counts: KnowledgeHealthCoreCounts;
};

export type KnowledgeHealthEntry = {
  id: string;
  path: string;
  reads: number;
} & (
  | { flag: "change" }
  | { flag: "broken"; linkCount: number }
  | { flag: "review-passed"; reviewSince?: string }
);

export type KnowledgeHealthProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  space: { id: string; name: string };
  counts: KnowledgeHealthCoreCounts;
  /** Supply drift counts only when the reader can see them. */
  driftCounts?: KnowledgeHealthDriftCounts;
  folders?: readonly KnowledgeHealthFolder[];
  waits?: Readonly<AgeHistogramCounts>;
  oldest?: string;
  entries?: readonly KnowledgeHealthEntry[];
  viewer?: boolean;
  /** Saved Space IDs for the data. The frame's scope controls are independent. */
  scopeIds?: readonly string[];
  order?: KnowledgeHealthOrder;
  defaultOrder?: KnowledgeHealthOrder;
  onOrderChange?: (order: KnowledgeHealthOrder) => void;
  seeAll?: Destination;
};

function flagWord(count: number, flag: (typeof coreFlags)[number]) {
  return count === 1 ? flag.name.toLowerCase() : flag.plural;
}

function FlagCounts({
  counts,
  driftCounts,
  space,
  phone,
}: Pick<KnowledgeHealthProps, "counts" | "driftCounts" | "space"> & {
  phone: boolean;
}) {
  const core = coreFlags.map((flag) => ({
    id: flag.id,
    label: flag.name,
    value: counts[flag.id],
  }));
  return (
    <div className={cx(styles.flags, phone && styles.phone)}>
      {phone ? (
        <CountStrip
          className={styles.countWords}
          variant="words"
          name="Knowledge flags"
          items={coreFlags.map((flag) => ({
            id: flag.id,
            label: flagWord(counts[flag.id], flag),
            count: counts[flag.id],
          }))}
        />
      ) : (
        <BarList name={`Knowledge flags in ${space.name}`} rows={core} />
      )}
      {driftCounts && (
        <CountStrip
          className={styles.countWords}
          variant="words"
          name="Flags of entries that drift"
          items={driftFlags.map(({ id, label }) => ({
            id,
            label,
            count: driftCounts[id],
          }))}
        />
      )}
    </div>
  );
}

function FolderFlags({
  folders,
  order,
  changesWaiting,
  oldest,
}: {
  folders: readonly KnowledgeHealthFolder[];
  order: KnowledgeHealthOrder;
  changesWaiting: number;
  oldest?: string;
}) {
  const t = useTranslations();
  const format = useFormats();
  const name = "Flags by top-level folder";
  const rows = folders
    .map(
      ({ id, name, counts }) =>
        ({
          id,
          label: name,
          value: coreFlags.reduce((sum, flag) => sum + counts[flag.id], 0),
          segments: coreFlags.map((flag) => ({
            id: flag.id,
            label: flagWord(counts[flag.id], flag),
            value: counts[flag.id],
          })),
        }) satisfies BarListRow,
    )
    .filter(({ value }) => value > 0)
    .sort((a, b) =>
      order === "alphabetical"
        ? format.compare(a.label, b.label)
        : b.value - a.value,
    );

  const table = barListTable(t, rows, {
    caption: name,
    rowColumn: "Folder",
    valueColumn: "Flags",
  });
  const columns = table.columns.map((column) =>
    column.id.startsWith("segment:") && typeof column.label === "string"
      ? {
          ...column,
          label: column.label.slice(0, 1).toUpperCase() + column.label.slice(1),
        }
      : column,
  );

  return (
    <Figure
      name={name}
      takeaway={
        changesWaiting > 0
          ? `${number.format(changesWaiting)} ${flagWord(changesWaiting, coreFlags[0])}.`
          : "No changes waiting."
      }
      continuation={
        changesWaiting > 0 && oldest ? `Oldest ${oldest}.` : undefined
      }
      table={rows.length > 0 ? { ...table, columns } : undefined}
    >
      {rows.length > 0 && <BarList name={name} rows={rows} />}
    </Figure>
  );
}

function FlaggedEntries({
  entries,
}: {
  entries: readonly KnowledgeHealthEntry[];
}) {
  const ranked = entries.toSorted((a, b) => b.reads - a.reads).slice(0, 8);
  return (
    <div className={styles.entries}>
      <p className={styles.takeaway}>
        Flagged entries, <span>most read by agents first.</span>
      </p>
      <ul
        role="list"
        aria-label="Flagged entries, most read by agents first"
        className={styles.rows}
      >
        {ranked.map((entry) => (
          <li key={entry.id} className={styles.row}>
            <span className={styles.book} aria-hidden="true">
              <Icon icon={BookOpen} size="sm" />
            </span>
            <p className={styles.path} title={entry.path}>
              {entry.path}
            </p>
            <StatusLabel
              className={styles.status}
              object="flag"
              state={entry.flag}
              count={
                entry.flag === "broken"
                  ? number.format(entry.linkCount)
                  : undefined
              }
              since={
                entry.flag === "review-passed" ? entry.reviewSince : undefined
              }
            />
            <span className={styles.reads}>
              {number.format(entry.reads)}{" "}
              {entry.reads === 1 ? "read" : "reads"}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function KnowledgeHealth({
  space,
  counts,
  driftCounts,
  folders = [],
  waits,
  oldest,
  entries = [],
  viewer,
  scopeIds,
  size = "M",
  state,
  order,
  defaultOrder = "most-flags",
  onOrderChange,
  seeAll,
  menu,
  cardClassName,
  ...frameProps
}: KnowledgeHealthProps) {
  const t = useTranslations();
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const boardOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const visibleDrift = viewer ? undefined : driftCounts;
  const inScope = !scopeIds?.length || scopeIds.includes(space.id);
  const hasFlags =
    inScope &&
    (coreFlags.some(({ id }) => counts[id] > 0) ||
      driftFlags.some(({ id }) => (visibleDrift?.[id] ?? 0) > 0));
  const empty = {
    kind: "empty",
    message: `No flags in ${space.name}`,
  } as const;
  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "bars" as const, ...state }
        : (!state || state.kind === "ready" || state.kind === "stale") &&
            !hasFlags
          ? empty
          : state;
  const flags = (
    <FlagCounts
      counts={counts}
      driftCounts={visibleDrift}
      space={space}
      phone={size === "phone"}
    />
  );
  const showDetails = size === "M" || size === "L";

  return (
    <WidgetFrame
      {...frameProps}
      className={cx(styles.frame, frameProps.className)}
      cardClassName={cx(styles.card, cardClassName)}
      size={size}
      title={title}
      icon={Flag}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: orders,
          onChange: (value) => {
            const next = orders.find((item) => item.value === value)?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
      seeAll={
        seeAll && hasFlags
          ? { ...seeAll, label: "See all in Health" }
          : undefined
      }
    >
      {(frameState?.kind === "ready" ||
        frameState?.kind === "stale" ||
        frameState === undefined) && (
        <>
          {showDetails ? (
            <div className={styles.columns}>
              {flags}
              <FolderFlags
                folders={folders}
                order={activeOrder}
                changesWaiting={counts.changesWaiting}
                oldest={oldest}
              />
              {size === "L" && waits && (
                <Figure
                  className={styles.waits}
                  name="Changes waiting, by how long"
                  takeaway={ageHistogramWords(t, waits, oldest)}
                  table={ageHistogramTable(t, waits, "Changes")}
                >
                  <AgeHistogram
                    name="Changes waiting, by wait"
                    counts={waits}
                  />
                </Figure>
              )}
            </div>
          ) : (
            flags
          )}
          {size === "L" && entries.length > 0 && (
            <FlaggedEntries entries={entries} />
          )}
        </>
      )}
    </WidgetFrame>
  );
}
