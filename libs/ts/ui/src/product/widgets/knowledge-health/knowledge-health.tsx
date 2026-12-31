"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { BookOpen, Flag } from "lucide-react";
import type { MouseEvent } from "react";
import { Icon } from "../../../icon";
import { BarSeries, type BarSeriesPoint } from "../../../patterns/bar-series";
import { CountStrip } from "../../../patterns/count-strip";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { Link } from "../../../primitives/link";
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

const coreFlags = [
  {
    id: "changesWaiting",
    wordKey: "ui.spaceOverview.knowledgeHealth.flagChangesWaitingWord",
  },
  {
    id: "brokenLinks",
    wordKey: "ui.spaceOverview.knowledgeHealth.flagBrokenLinksWord",
  },
  {
    id: "reviewDatesPassed",
    wordKey: "ui.spaceOverview.knowledgeHealth.flagReviewDatesPassedWord",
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
  {
    id: "unused",
    labelKey: "ui.spaceOverview.knowledgeHealth.driftUnused",
  },
] as const;

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type KnowledgeHealthCoreCounts = Readonly<
  Record<(typeof coreFlags)[number]["id"], number>
>;

export type KnowledgeHealthDriftCounts = Partial<
  Readonly<Record<(typeof driftFlags)[number]["id"], number>>
>;

export type KnowledgeHealthEntry = {
  id: string;
  path: string;
  reads: number;
  href?: string;
} & (
  | { flag: "change" }
  | { flag: "broken"; linkCount: number }
  | { flag: "review-passed"; reviewSince?: string; reviewDate?: string }
);

export type KnowledgeHealthProps = Omit<
  WidgetFrameProps,
  | "title"
  | "icon"
  | "children"
  | "footer"
  | "seeAll"
  | "loadingPlaceholder"
  | "size"
> & {
  space: { id: string; name: string };
  counts: KnowledgeHealthCoreCounts;
  /** Supply drift counts only when the reader can see them. */
  driftCounts?: KnowledgeHealthDriftCounts;
  entries?: readonly KnowledgeHealthEntry[];
  totalFlagged?: number;
  viewer?: boolean;
  /** Saved Space IDs for the data. The frame's scope controls are independent. */
  scopeIds?: readonly string[];
  seeAll?: Destination;
  onNavigateEntry?: (
    href: string,
    event: MouseEvent<HTMLAnchorElement>,
  ) => void;
};

const flagRank = {
  broken: 0,
  "review-passed": 1,
  change: 2,
} as const;

const maxEntries = 3;

function compareEntries(a: KnowledgeHealthEntry, b: KnowledgeHealthEntry) {
  const rank = flagRank[a.flag] - flagRank[b.flag];
  if (rank !== 0) return rank;
  if (a.flag === "review-passed" && b.flag === "review-passed") {
    if (a.reviewDate && b.reviewDate) {
      if (a.reviewDate < b.reviewDate) return -1;
      if (a.reviewDate > b.reviewDate) return 1;
    } else if (a.reviewDate) return -1;
    else if (b.reviewDate) return 1;
  }
  if (a.reads !== b.reads) return b.reads - a.reads;
  if (a.id < b.id) return -1;
  if (a.id > b.id) return 1;
  return 0;
}

function FlagCounts({
  counts,
  driftCounts,
}: Pick<KnowledgeHealthProps, "counts" | "driftCounts">) {
  const t = useTranslations();
  const items = [
    ...coreFlags.flatMap((flag) => {
      const count = counts[flag.id];
      return count > 0
        ? [
            {
              id: flag.id,
              label: t(flag.wordKey, { count }),
              count,
            },
          ]
        : [];
    }),
    ...(driftCounts
      ? driftFlags.flatMap(({ id, labelKey }) => {
          const count = driftCounts[id];
          return count !== undefined && count > 0
            ? [{ id, label: t(labelKey), count }]
            : [];
        })
      : []),
  ];

  return (
    <CountStrip
      className={styles.countWords}
      variant="words"
      cap={Number.MAX_SAFE_INTEGER}
      name={t("ui.spaceOverview.knowledgeHealth.knowledgeFlags")}
      items={items}
    />
  );
}

function FlaggedEntries({
  entries,
  onNavigateEntry,
}: {
  entries: readonly KnowledgeHealthEntry[];
  onNavigateEntry?: KnowledgeHealthProps["onNavigateEntry"];
}) {
  const t = useTranslations();
  const format = useFormats();
  const ranked = entries.toSorted(compareEntries).slice(0, maxEntries);
  return (
    <ul
      role="list"
      aria-label={t("ui.spaceOverview.knowledgeHealth.flaggedEntriesLabel")}
      className={styles.rows}
    >
      {ranked.map((entry) => {
        const href = entry.href;
        return (
          <li key={entry.id} className={styles.row}>
            <span className={styles.book} aria-hidden="true">
              <Icon icon={BookOpen} size="sm" />
            </span>
            <div className={styles.rowContent}>
              {href ? (
                <Link
                  href={href}
                  variant="ink"
                  className={styles.pathLink}
                  onClick={
                    onNavigateEntry
                      ? (event) => {
                          onNavigateEntry(href, event);
                        }
                      : undefined
                  }
                >
                  <span className={styles.path} title={entry.path}>
                    {entry.path}
                  </span>
                </Link>
              ) : (
                <span className={styles.path} title={entry.path}>
                  {entry.path}
                </span>
              )}
              <span className={styles.facts}>
                <StatusLabel
                  className={styles.status}
                  object="flag"
                  state={entry.flag}
                  count={
                    entry.flag === "broken" && entry.linkCount > 0
                      ? format.number(entry.linkCount)
                      : undefined
                  }
                  since={
                    entry.flag === "review-passed"
                      ? entry.reviewSince
                      : undefined
                  }
                />
                {entry.reads > 0 && (
                  <span className={styles.reads}>
                    {t("ui.spaceOverview.knowledgeHealth.readCount", {
                      count: entry.reads,
                    })}
                  </span>
                )}
              </span>
            </div>
          </li>
        );
      })}
    </ul>
  );
}

export function KnowledgeHealth({
  space,
  counts,
  driftCounts,
  entries = [],
  totalFlagged,
  viewer,
  scopeIds,
  state,
  seeAll,
  menu,
  onNavigateEntry,
  cardClassName,
  ...frameProps
}: KnowledgeHealthProps) {
  const t = useTranslations();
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
  const flaggedTotal = totalFlagged ?? entries.length;
  const seeAllLabel =
    flaggedTotal > maxEntries
      ? t("ui.spaceOverview.knowledgeHealth.seeAllCount", {
          count: flaggedTotal,
        })
      : t("ui.spaceOverview.knowledgeHealth.seeAll");

  return (
    <WidgetFrame
      {...frameProps}
      className={cx(styles.frame, frameProps.className)}
      cardClassName={cardClassName}
      title={t("ui.spaceOverview.knowledgeHealth.title")}
      icon={Flag}
      state={frameState}
      menu={menu}
      seeAll={
        seeAll && hasFlags ? { ...seeAll, label: seeAllLabel } : undefined
      }
    >
      {(frameState?.kind === "ready" ||
        frameState?.kind === "stale" ||
        frameState === undefined) && (
        <>
          <FlagCounts counts={counts} driftCounts={visibleDrift} />
          {entries.length > 0 && (
            <FlaggedEntries
              entries={entries}
              onNavigateEntry={onNavigateEntry}
            />
          )}
        </>
      )}
    </WidgetFrame>
  );
}
