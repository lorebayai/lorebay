"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { BookOpen, Flag } from "lucide-react";
import type { MouseEvent, ReactNode } from "react";
import { Icon } from "../../../icon";
import { BarSeries, type BarSeriesPoint } from "../../../patterns/bar-series";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { Link } from "../../../primitives/link";
import { cx } from "../../../styles/cx";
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

const coreFlags = ["brokenLinks", "reviewDatesPassed"] as const;

const driftFlags = [
  "changedSinceMarkedUpToDate",
  "orphaned",
  "unused",
] as const;

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type KnowledgeHealthCoreCounts = Readonly<
  Record<(typeof coreFlags)[number], number>
>;

export type KnowledgeHealthDriftCounts = Partial<
  Readonly<Record<(typeof driftFlags)[number], number>>
>;

export type KnowledgeHealthEntry = {
  id: string;
  name?: string;
  path: string;
  reads: number;
  href?: string;
} & (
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
  | "menu"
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

function entryTitle(entry: KnowledgeHealthEntry) {
  if (entry.name) return entry.name;
  const parts = entry.path.split(" \u203a ");
  return parts.at(-1) ?? entry.path;
}

function FlagSummary({
  counts,
  driftCounts,
  totalFlagged,
}: Pick<KnowledgeHealthProps, "counts" | "driftCounts" | "totalFlagged">) {
  const t = useTranslations();
  const format = useFormats();
  const kinds: string[] = [];
  if (counts.brokenLinks > 0) {
    kinds.push(
      t("ui.spaceOverview.knowledgeHealth.summaryBrokenLinks", {
        count: counts.brokenLinks,
        number: format.number(counts.brokenLinks),
      }),
    );
  }
  if (counts.reviewDatesPassed > 0) {
    kinds.push(
      t("ui.spaceOverview.knowledgeHealth.summaryReviewPassed", {
        number: format.number(counts.reviewDatesPassed),
      }),
    );
  }
  if (driftCounts) {
    const changed = driftCounts.changedSinceMarkedUpToDate ?? 0;
    if (changed > 0) {
      kinds.push(
        t("ui.spaceOverview.knowledgeHealth.summaryChanged", {
          number: format.number(changed),
        }),
      );
    }
    const orphaned = driftCounts.orphaned ?? 0;
    if (orphaned > 0) {
      kinds.push(
        t("ui.spaceOverview.knowledgeHealth.summaryOrphaned", {
          number: format.number(orphaned),
        }),
      );
    }
    const unused = driftCounts.unused ?? 0;
    if (unused > 0) {
      kinds.push(
        t("ui.spaceOverview.knowledgeHealth.summaryUnused", {
          number: format.number(unused),
        }),
      );
    }
  }
  const [first, second] = kinds;
  const bold = { b: (chunks: ReactNode) => <b>{chunks}</b> };

  if (totalFlagged !== undefined && totalFlagged > 0) {
    const number = format.number(totalFlagged);
    if (first !== undefined && second !== undefined) {
      return (
        <p className={styles.summary}>
          {t.rich("ui.spaceOverview.knowledgeHealth.summaryWithTwo", {
            count: totalFlagged,
            number,
            first,
            second,
            ...bold,
          })}
        </p>
      );
    }
    if (first !== undefined) {
      return (
        <p className={styles.summary}>
          {t.rich("ui.spaceOverview.knowledgeHealth.summaryWithOne", {
            count: totalFlagged,
            number,
            first,
            ...bold,
          })}
        </p>
      );
    }
    return (
      <p className={styles.summary}>
        {t.rich("ui.spaceOverview.knowledgeHealth.summaryTotal", {
          count: totalFlagged,
          number,
          ...bold,
        })}
      </p>
    );
  }

  if (first !== undefined && second !== undefined) {
    return (
      <p className={styles.summary}>
        {t("ui.spaceOverview.knowledgeHealth.summaryPair", {
          first,
          second,
        })}
      </p>
    );
  }
  if (first !== undefined) {
    return <p className={styles.summary}>{first}</p>;
  }
  return null;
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
  const nameCounts = new Map<string, number>();
  for (const entry of ranked) {
    const title = entryTitle(entry);
    nameCounts.set(title, (nameCounts.get(title) ?? 0) + 1);
  }
  return (
    <ul
      role="list"
      aria-label={t("ui.spaceOverview.knowledgeHealth.flaggedEntriesLabel")}
      className={styles.rows}
    >
      {ranked.map((entry) => {
        const href = entry.href;
        const title = entryTitle(entry);
        const label = (nameCounts.get(title) ?? 0) > 1 ? entry.path : title;
        const fact =
          entry.flag === "broken"
            ? entry.linkCount > 0
              ? t("ui.spaceOverview.knowledgeHealth.rowBrokenLinks", {
                  count: entry.linkCount,
                  number: format.number(entry.linkCount),
                })
              : t("ui.spaceOverview.knowledgeHealth.rowBrokenLink")
            : entry.reviewSince
              ? t("ui.spaceOverview.knowledgeHealth.rowReviewPassedOn", {
                  since: entry.reviewSince,
                })
              : t("ui.spaceOverview.knowledgeHealth.rowReviewPassed");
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
                    {label}
                  </span>
                </Link>
              ) : (
                <span className={styles.path} title={entry.path}>
                  {label}
                </span>
              )}
              <p className={styles.fact} title={fact}>
                {fact}
              </p>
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
  onTitleOpen,
  onNavigateEntry,
  cardClassName,
  ...frameProps
}: KnowledgeHealthProps) {
  const t = useTranslations();
  const visibleDrift = viewer ? undefined : driftCounts;
  const inScope = !scopeIds?.length || scopeIds.includes(space.id);
  const hasFlags =
    inScope &&
    (coreFlags.some((id) => counts[id] > 0) ||
      driftFlags.some((id) => (visibleDrift?.[id] ?? 0) > 0));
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
  const titleOpen =
    onTitleOpen ??
    (hasFlags &&
    frameState?.kind !== "loading" &&
    frameState?.kind !== "failed" &&
    seeAll
      ? seeAll.onClick
        ? seeAll.onClick
        : () => {
            window.location.assign(seeAll.href);
          }
      : undefined);

  return (
    <WidgetFrame
      {...frameProps}
      className={cx(styles.frame, frameProps.className)}
      cardClassName={cardClassName}
      title={t("ui.spaceOverview.knowledgeHealth.title")}
      icon={Flag}
      state={frameState}
      onTitleOpen={titleOpen}
      seeAll={
        seeAll && hasFlags ? { ...seeAll, label: seeAllLabel } : undefined
      }
    >
      {(frameState?.kind === "ready" ||
        frameState?.kind === "stale" ||
        frameState === undefined) && (
        <>
          <FlagSummary
            counts={counts}
            driftCounts={visibleDrift}
            totalFlagged={totalFlagged}
          />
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
