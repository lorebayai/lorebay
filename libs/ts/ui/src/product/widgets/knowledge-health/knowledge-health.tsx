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
  const t = useTranslations();
  const format = useFormats();
  return (
    <div className={styles.overviewStats}>
      <p>
        <strong>{format.number(entries)}</strong>
        <span>{t("ui.spaceOverview.knowledgeHealth.entries")}</span>
      </p>
      <p>
        <strong>{format.number(toFix)}</strong>
        <span>{t("ui.spaceOverview.knowledgeHealth.toFix")}</span>
      </p>
      <div className={styles.overviewReads}>
        <p>
          <strong>{format.number(readTotal)}</strong>
          <span>{t("ui.spaceOverview.knowledgeHealth.agentReads14Days")}</span>
        </p>
        <BarSeries
          name={t("ui.spaceOverview.knowledgeHealth.agentReadsChartName", {
            total: readTotal,
          })}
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

const orderValues = ["most-flags", "alphabetical"] as const;
const coreFlags = [
  {
    id: "changesWaiting",
    nameKey: "ui.spaceOverview.knowledgeHealth.flagChangesWaiting",
    wordKey: "ui.spaceOverview.knowledgeHealth.flagChangesWaitingWord",
    columnKey: "ui.spaceOverview.knowledgeHealth.flagChangesWaitingColumn",
  },
  {
    id: "brokenLinks",
    nameKey: "ui.spaceOverview.knowledgeHealth.flagBrokenLinks",
    wordKey: "ui.spaceOverview.knowledgeHealth.flagBrokenLinksWord",
    columnKey: "ui.spaceOverview.knowledgeHealth.flagBrokenLinksColumn",
  },
  {
    id: "reviewDatesPassed",
    nameKey: "ui.spaceOverview.knowledgeHealth.flagReviewDatesPassed",
    wordKey: "ui.spaceOverview.knowledgeHealth.flagReviewDatesPassedWord",
    columnKey: "ui.spaceOverview.knowledgeHealth.flagReviewDatesPassedColumn",
  },
] as const;
const driftFlags = [
  {
    id: "changedSinceMarkedUpToDate",
    labelKey: "ui.spaceOverview.knowledgeHealth.driftChanged",
  },
  {
    id: "orphaned",
    labelKey: "ui.spaceOverview.knowledgeHealth.driftOrphaned",
  },
  { id: "unused", labelKey: "ui.spaceOverview.knowledgeHealth.driftUnused" },
] as const;

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type KnowledgeHealthOrder = (typeof orderValues)[number];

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

function FlagCounts({
  counts,
  driftCounts,
  space,
  phone,
}: Pick<KnowledgeHealthProps, "counts" | "driftCounts" | "space"> & {
  phone: boolean;
}) {
  const t = useTranslations();
  const core = coreFlags.map((flag) => ({
    id: flag.id,
    label: t(flag.nameKey),
    value: counts[flag.id],
  }));
  return (
    <div className={cx(styles.flags, phone && styles.phone)}>
      {phone ? (
        <CountStrip
          className={styles.countWords}
          variant="words"
          name={t("ui.spaceOverview.knowledgeHealth.knowledgeFlags")}
          items={coreFlags.map((flag) => ({
            id: flag.id,
            label: t(flag.wordKey, { count: counts[flag.id] }),
            count: counts[flag.id],
          }))}
        />
      ) : (
        <BarList
          name={t("ui.spaceOverview.knowledgeHealth.knowledgeFlagsInSpace", {
            space: `\u2068${space.name}\u2069`,
          })}
          rows={core}
        />
      )}
      {driftCounts && (
        <CountStrip
          className={styles.countWords}
          variant="words"
          name={t("ui.spaceOverview.knowledgeHealth.driftFlags")}
          items={driftFlags.map(({ id, labelKey }) => ({
            id,
            label: t(labelKey),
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
  const name = t("ui.spaceOverview.knowledgeHealth.flagsByFolder");
  const rows = folders
    .map(
      ({ id, name, counts }) =>
        ({
          id,
          label: name,
          value: coreFlags.reduce((sum, flag) => sum + counts[flag.id], 0),
          segments: coreFlags.map((flag) => ({
            id: flag.id,
            label: t(flag.wordKey, { count: counts[flag.id] }),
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
    rowColumn: t("ui.spaceOverview.knowledgeHealth.folderColumn"),
    valueColumn: t("ui.spaceOverview.knowledgeHealth.flagsColumn"),
  });
  const columnKeys = new Map<string, (typeof coreFlags)[number]["columnKey"]>(
    coreFlags.map((flag) => [`segment:${flag.id}`, flag.columnKey]),
  );
  const columns = table.columns.map((column) => {
    const key = columnKeys.get(column.id);
    return key ? { ...column, label: t(key) } : column;
  });

  return (
    <Figure
      name={name}
      takeaway={
        changesWaiting > 0
          ? t("ui.spaceOverview.knowledgeHealth.changesWaitingCount", {
              count: changesWaiting,
            })
          : t("ui.spaceOverview.knowledgeHealth.noChangesWaiting")
      }
      continuation={
        changesWaiting > 0 && oldest
          ? t("ui.spaceOverview.knowledgeHealth.oldest", { oldest })
          : undefined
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
  const t = useTranslations();
  const format = useFormats();
  const ranked = entries.toSorted((a, b) => b.reads - a.reads).slice(0, 8);
  return (
    <div className={styles.entries}>
      <p className={styles.takeaway}>
        {t.rich("ui.spaceOverview.knowledgeHealth.flaggedEntriesTakeaway", {
          muted: (chunks) => <span>{chunks}</span>,
        })}
      </p>
      <ul
        role="list"
        aria-label={t("ui.spaceOverview.knowledgeHealth.flaggedEntriesLabel")}
        className={styles.rows}
      >
        {ranked.map((entry) => (
          <li key={entry.id} className={styles.row}>
            <span className={styles.book} aria-hidden="true">
              <Icon icon={BookOpen} size="sm" />
            </span>
            <div className={styles.rowContent}>
              <p className={styles.path} title={entry.path}>
                {entry.path}
              </p>
              <span className={styles.facts}>
                <StatusLabel
                  className={styles.status}
                  object="flag"
                  state={entry.flag}
                  count={
                    entry.flag === "broken"
                      ? format.number(entry.linkCount)
                      : undefined
                  }
                  since={
                    entry.flag === "review-passed"
                      ? entry.reviewSince
                      : undefined
                  }
                />
                <span className={styles.reads}>
                  {t("ui.spaceOverview.knowledgeHealth.readCount", {
                    count: entry.reads,
                  })}
                </span>
              </span>
            </div>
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
  const orders = [
    {
      value: "most-flags",
      label: t("ui.spaceOverview.knowledgeHealth.orderMostFlags"),
    },
    {
      value: "alphabetical",
      label: t("ui.spaceOverview.knowledgeHealth.orderAlphabetical"),
    },
  ] as const;
  const boardOrder = orderValues.find((value) => value === menu?.order?.value);
  const activeOrder = boardOrder ?? order ?? localOrder;
  const visibleDrift = viewer ? undefined : driftCounts;
  const inScope = !scopeIds?.length || scopeIds.includes(space.id);
  const hasFlags =
    inScope &&
    (coreFlags.some(({ id }) => counts[id] > 0) ||
      driftFlags.some(({ id }) => (visibleDrift?.[id] ?? 0) > 0));
  const empty = {
    kind: "empty",
    message: t("ui.spaceOverview.knowledgeHealth.emptyInSpace", {
      space: `\u2068${space.name}\u2069`,
    }),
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
      title={t("ui.spaceOverview.knowledgeHealth.title")}
      icon={Flag}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: orders,
          onChange: (value) => {
            const next = orderValues.find((item) => item === value);
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
      seeAll={
        seeAll && hasFlags
          ? { ...seeAll, label: t("ui.spaceOverview.knowledgeHealth.seeAll") }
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
                  name={t(
                    "ui.spaceOverview.knowledgeHealth.changesWaitingByWait",
                  )}
                  takeaway={ageHistogramWords(t, waits, oldest)}
                  table={ageHistogramTable(
                    t,
                    waits,
                    t("ui.spaceOverview.sinceYouLooked.valueColumn"),
                  )}
                >
                  <AgeHistogram
                    name={t(
                      "ui.spaceOverview.knowledgeHealth.changesWaitingChart",
                    )}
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
