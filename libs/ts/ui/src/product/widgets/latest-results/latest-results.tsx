"use client";

import { useLocale, useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { formats, useFormats } from "../../../format";
import {
  Archive,
  AudioLines,
  Code2,
  File,
  FileText,
  Film,
  Image,
  Link2,
  Presentation,
  Sheet,
  type LucideIcon,
} from "lucide-react";
import { useState } from "react";
import {
  BarSeries,
  barSeriesTable,
  type BarSeriesPoint,
} from "../../../patterns/bar-series";
import { Figure } from "../../../patterns/figure";
import { calendarDay } from "../../../patterns/timeline-chart";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { Tag } from "../../../primitives/tag";
import { Button } from "../../../primitives/button";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import type { FileKind } from "../../files/file-thumbnail/cover";
import { FileListRow } from "../../files/file-list-row/file-list-row";
import { FileShelf } from "../../files/file-shelf";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import { resolveStatusLabel } from "../../shared/status-label/status-label";
import styles from "./latest-results.module.css";

const orderValues = ["newest-delivered", "for-me-first", "by-space"] as const;
export const latestResultsSizeLimits = { S: 3, M: 5, L: 8, phone: 5 };
const dayMs = 86_400_000;
const isolate = (text: string) => `\u2068${text}\u2069`;

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type LatestResultsOrder = (typeof orderValues)[number];

export function latestResultOrderOptions(t: Translate) {
  return [
    {
      value: orderValues[0],
      label: t("ui.widgets.latestResults.orderNewestDelivered"),
    },
    {
      value: orderValues[1],
      label: t("ui.widgets.latestResults.orderForMeFirst"),
    },
    {
      value: orderValues[2],
      label: t("ui.widgets.latestResults.orderBySpace"),
    },
  ] as const;
}

export type LatestResult = {
  id: string;
  taskKey: string;
  title: string;
  href: string;
  space: { id: string; name: string };
  goal?: string;
  agent: Pick<AgentMarkProps, "name" | "letter" | "tone" | "harness">;
  file: {
    name: string;
    kind: string;
    facts: string;
    preview?: FileThumbnailPreview;
  };
  review: StatusState<"review">;
  waitsOnId?: string;
  age: string;
  /** Minutes since delivery at the same reporting time for all results. */
  ageMinutes: number;
  /** Local calendar date as YYYY-MM-DD in the reporting time zone. */
  deliveredOn: string;
};

export type LatestResultsHistoricalArrival = {
  spaceId: string;
  /** Local calendar date as YYYY-MM-DD in the reporting time zone. */
  date: string;
  count: number;
};

export type LatestResultsProps = Omit<
  WidgetFrameProps,
  | "title"
  | "icon"
  | "children"
  | "footer"
  | "seeAll"
  | "loadingPlaceholder"
  | "results"
> & {
  /** Results the reader can open, before applying the saved scope. */
  results: readonly LatestResult[];
  /** Every delivered result, where `results` leaves out ones another widget shows. */
  delivered?: readonly LatestResult[];
  /** Additional results by day from the same visible spaces, excluding records in results. */
  historicalArrivals?: readonly LatestResultsHistoricalArrival[];
  /** Local calendar date as YYYY-MM-DD in the reporting time zone. */
  today: string;
  /** `results` is only part of what was delivered, so its counts are lower bounds. */
  atLeast?: boolean;
  readerId: string;
  /** Omit for Home. Space context always stays within this space. */
  spaceId?: string;
  /** Saved Space IDs for Home, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  order?: LatestResultsOrder;
  /** Orders the menu offers. With fewer than two it offers no order. */
  orders?: readonly LatestResultsOrder[];
  defaultOrder?: LatestResultsOrder;
  onOrderChange?: (order: LatestResultsOrder) => void;
  seeAll?: Destination;
  variant?: "cover-shelf";
  /** Cards to show. Defaults to the size's own number, and to every result on a computer's cover shelf. */
  limit?: number;
  /** Set false to leave out the 30 days of arrivals at L. */
  arrivals?: boolean;
  onOpenResult?: (result: LatestResult) => void;
};

function kindFallbackIcon(kind: string): LucideIcon {
  const key = kind.trim().toLowerCase();
  if (key.includes("sheet") || key.includes("csv") || key.includes("excel")) {
    return Sheet;
  }
  if (
    key.includes("image") ||
    key.includes("photo") ||
    key.includes("png") ||
    key.includes("jpg") ||
    key.includes("svg")
  ) {
    return Image;
  }
  if (
    key.includes("presentation") ||
    key.includes("slide") ||
    key.includes("deck")
  ) {
    return Presentation;
  }
  if (
    key.includes("code") ||
    key.includes("json") ||
    key.includes("yaml") ||
    key.includes("script")
  ) {
    return Code2;
  }
  if (key.includes("video")) return Film;
  if (key.includes("audio")) return AudioLines;
  if (key.includes("link")) return Link2;
  if (key.includes("archive") || key.includes("zip")) return Archive;
  if (
    key.includes("markdown") ||
    key.includes("text") ||
    key.includes("pdf") ||
    key.includes("doc")
  ) {
    return FileText;
  }
  return File;
}

function fallbackPreview(file: LatestResult["file"]): FileThumbnailPreview {
  return (
    file.preview ?? {
      kind: "kind",
      icon: kindFallbackIcon(file.kind),
      extension: file.kind,
      size: file.facts,
    }
  );
}

function fileCoverKind(kind: string): FileKind {
  const key = kind.trim().toLowerCase();
  if (key.includes("sheet") || key.includes("csv") || key.includes("excel")) {
    return "sheet";
  }
  if (
    key.includes("image") ||
    key.includes("photo") ||
    key.includes("png") ||
    key.includes("jpg") ||
    key.includes("svg")
  ) {
    return "image";
  }
  if (
    key.includes("presentation") ||
    key.includes("slide") ||
    key.includes("deck")
  ) {
    return "deck";
  }
  if (key.includes("video")) return "video";
  if (key.includes("link")) return "link";
  if (key.includes("archive") || key.includes("zip")) return "archive";
  if (key.includes("pdf")) return "pdf";
  return "document";
}

function ResultCard({ result }: { result: LatestResult }) {
  const t = useTranslations();
  const { title, file, agent, age, review, goal, href } = result;

  return (
    <a className={styles.result} href={href}>
      <span className={styles.previewWell}>
        <FileThumbnail
          className={styles.preview}
          preview={fallbackPreview(file)}
        />
      </span>
      <VisuallyHidden>
        {t("ui.widgets.latestResults.openResult", { title: isolate(title) })}
      </VisuallyHidden>
      <b className={styles.resultTitle} dir="auto" aria-hidden="true">
        {title}
      </b>
      <span className={styles.facts}>
        {file.kind} · {file.facts}
      </span>
      <span className={styles.byline}>
        <AgentMark className={styles.agent} {...agent} nested />
        <span className={styles.resultAge}>
          {" "}
          · <bdi>{age}</bdi>
        </span>
      </span>
      <span className={styles.tags}>
        <StatusLabel className={styles.review} object="review" state={review} />
        {goal && (
          <Tag variant="plain" className={styles.goal} title={goal}>
            {goal}
          </Tag>
        )}
      </span>
    </a>
  );
}

export function arrivalPoints(
  results: readonly { deliveredOn?: string }[],
  historicalArrivals: readonly LatestResultsHistoricalArrival[],
  today: string,
  locale: string,
): BarSeriesPoint[] {
  const dayLabel = formats(locale, "UTC").monthDay;
  const counts = new Map<string, number>();
  for (const { date, count } of historicalArrivals) {
    counts.set(date, (counts.get(date) ?? 0) + count);
  }
  for (const { deliveredOn } of results) {
    if (deliveredOn)
      counts.set(deliveredOn, (counts.get(deliveredOn) ?? 0) + 1);
  }
  const end = calendarDay(today);
  return Array.from({ length: 30 }, (_, index) => {
    const date = new Date((end - 29 + index) * dayMs);
    const id = date.toISOString().slice(0, 10);
    return {
      id,
      label: dayLabel(date),
      value: counts.get(id) ?? 0,
      incomplete: index === 29,
    };
  });
}

export function Arrivals({ points }: { points: readonly BarSeriesPoint[] }) {
  const t = useTranslations();
  const total = points.reduce((sum, point) => sum + point.value, 0);
  const name = t("ui.widgets.latestResults.arrivalsTitle");

  return (
    <Figure
      className={styles.arrivalsFigure}
      name={name}
      takeaway={t("ui.widgets.latestResults.arrivalsTotal", { count: total })}
      continuation={t("ui.widgets.latestResults.arrivalsToday", {
        count: points.at(-1)?.value ?? 0,
      })}
      table={barSeriesTable(t, points, {
        caption: name,
        unit: "count",
        valueColumn: t("ui.widgets.latestResults.resultsColumn"),
      })}
    >
      <BarSeries
        className={styles.arrivals}
        name={t("ui.widgets.latestResults.resultsPerDay")}
        points={points}
        unit="count"
        values="peak"
      />
    </Figure>
  );
}

function waitingOnYou(t: Translate, count: number, atLeast?: boolean) {
  // What a partial list leaves out may still wait on the reader.
  if (count === 0 && atLeast) return null;
  return t(
    atLeast
      ? "ui.widgets.latestResults.waitingOnYouAtLeast"
      : "ui.widgets.latestResults.waitingOnYou",
    { count },
  );
}

export function LatestResultsSample() {
  const t = useTranslations();
  return (
    <span className={styles.sample}>
      <span className={styles.sampleTiles}>
        <span>{t("ui.widgets.latestResults.sampleDeck")}</span>
        <span>{t("ui.widgets.latestResults.sampleSheet")}</span>
        <span>{t("ui.widgets.kinds.link")}</span>
      </span>
      <b>{t("ui.widgets.latestResults.sample")}</b>
    </span>
  );
}

export function LatestResults({
  results,
  delivered = results,
  historicalArrivals = [],
  today,
  atLeast,
  readerId,
  spaceId,
  scopeIds,
  order,
  orders: offeredOrders,
  defaultOrder = "newest-delivered",
  onOrderChange,
  seeAll,
  menu,
  size = "M",
  state,
  className,
  cardClassName,
  variant,
  limit = variant === "cover-shelf" && size !== "phone"
    ? undefined
    : latestResultsSizeLimits[size],
  arrivals = true,
  onOpenResult,
  ...frameProps
}: LatestResultsProps) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const title = t("ui.widgets.latestResults.title");
  const orders = latestResultOrderOptions(t);
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const options = orders.filter(
    ({ value }) => offeredOrders?.includes(value) ?? true,
  );
  const boardOrder = options.find(({ value }) => value === menu?.order?.value);
  const chosenOrder = boardOrder?.value ?? order ?? localOrder;
  const activeOrder = options.some(({ value }) => value === chosenOrder)
    ? chosenOrder
    : (options[0]?.value ?? "newest-delivered");
  const inScope = (id: string) =>
    spaceId !== undefined
      ? id === spaceId
      : !scopeIds?.length || scopeIds.includes(id);
  const forMe = ({ waitsOnId }: LatestResult) => waitsOnId === readerId;
  const visible = results.filter(({ space }) => inScope(space.id));
  const sorted = visible.sort((a, b) => {
    const newest = a.ageMinutes - b.ageMinutes;
    if (activeOrder === "for-me-first") {
      return Number(forMe(b)) - Number(forMe(a)) || newest;
    }
    if (activeOrder === "by-space") {
      return format.compare(a.space.name, b.space.name) || newest;
    }
    return newest;
  });
  const displayed = sorted.slice(0, limit);
  const single =
    variant === "cover-shelf" && displayed.length === 1
      ? displayed[0]
      : undefined;
  const empty = {
    kind: "empty",
    message: t("ui.widgets.latestResults.empty"),
    illustration: <LatestResultsSample />,
  } as const;
  const isLarge = size === "L";
  const showsData = !state || state.kind === "ready" || state.kind === "stale";
  const points =
    isLarge && showsData && arrivals
      ? arrivalPoints(
          delivered.filter(({ space }) => inScope(space.id)),
          historicalArrivals.filter(({ spaceId }) => inScope(spaceId)),
          today,
          locale,
        )
      : undefined;
  const hasCards = visible.length > 0;
  const hasArrivals = points?.some(({ value }) => value > 0);
  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : showsData && !hasCards && !hasArrivals
          ? empty
          : state;
  const ready =
    frameState === undefined ||
    frameState.kind === "ready" ||
    frameState.kind === "stale";
  const reviewCount = visible.filter(
    ({ review }) => review === "to-review",
  ).length;
  const myCount = visible.filter(forMe).length;
  const waiting = waitingOnYou(t, myCount, atLeast);

  return (
    <WidgetFrame
      {...frameProps}
      data-variant={variant}
      className={cx(styles.frame, className)}
      cardClassName={cx(
        styles.card,
        variant === "cover-shelf" && ready && styles.filesCard,
        cardClassName,
      )}
      size={size}
      title={title}
      icon={variant === "cover-shelf" ? undefined : FileText}
      state={frameState}
      menu={
        menu || options.length > 1
          ? {
              ...menu,
              order:
                options.length > 1
                  ? {
                      value: activeOrder,
                      options,
                      onChange: (value) => {
                        const next = options.find(
                          (item) => item.value === value,
                        )?.value;
                        if (!next) return;
                        setLocalOrder(next);
                        onOrderChange?.(next);
                        menu?.order?.onChange(next);
                      },
                    }
                  : undefined,
            }
          : undefined
      }
      headerActions={
        variant === "cover-shelf" && seeAll ? (
          <Button
            variant="ghost"
            size="sm"
            aria-label={t("ui.widgets.latestResults.seeAllLabel")}
            onClick={seeAll.onClick}
            render={seeAll.href ? <a href={seeAll.href} /> : undefined}
          >
            {t("ui.widgets.latestResults.seeAll")}
          </Button>
        ) : (
          frameProps.headerActions
        )
      }
      seeAll={
        variant !== "cover-shelf" && seeAll && hasCards
          ? {
              ...seeAll,
              label:
                spaceId === undefined
                  ? t("ui.widgets.latestResults.seeAllResults")
                  : t("ui.widgets.seeAllInFiles"),
            }
          : undefined
      }
    >
      {ready && variant === "cover-shelf" && (
        <>
          {single ? (
            <ul className={styles.singleResult} role="list" aria-label={title}>
              <FileListRow
                id={single.id}
                title={single.title}
                description={
                  <span className={styles.singleDescription}>
                    <AgentMark {...single.agent} nested />
                    {size !== "phone" && (
                      <>
                        <span aria-hidden="true"> · </span>
                        <span dir="auto">{single.file.name}</span>
                      </>
                    )}
                  </span>
                }
                cover={{
                  kind: fileCoverKind(single.file.kind),
                  image:
                    single.file.preview?.kind === "image" &&
                    "src" in single.file.preview
                      ? single.file.preview.src
                      : undefined,
                }}
                mark={
                  single.review === "to-review"
                    ? (resolveStatusLabel(t, {
                        object: "review",
                        state: "to-review",
                      })?.label ?? undefined)
                    : undefined
                }
                markTone={
                  single.review === "to-review" ? "to-review" : undefined
                }
                phone={size === "phone"}
                onOpen={
                  onOpenResult
                    ? () => {
                        onOpenResult(single);
                      }
                    : undefined
                }
              />
            </ul>
          ) : (
            hasCards && (
              <FileShelf
                title={title}
                variant="deliveries"
                items={displayed.map((result) => ({
                  id: result.id,
                  title: result.title,
                  note: size === "phone" ? undefined : result.file.name,
                  preview: fallbackPreview(result.file),
                  author: <AgentMark {...result.agent} nested />,
                  state:
                    result.review === "to-review"
                      ? (resolveStatusLabel(t, {
                          object: "review",
                          state: "to-review",
                        })?.label ?? undefined)
                      : undefined,
                  stateTone:
                    result.review === "to-review" ? "to-review" : undefined,
                  href: result.href,
                  onOpen: onOpenResult
                    ? () => {
                        onOpenResult(result);
                      }
                    : undefined,
                }))}
              />
            )
          )}
          {points && hasArrivals && (
            <div className={styles.fileArrivals}>
              <span>
                {t("ui.widgets.latestResults.filesDelivered")}{" "}
                <small>{t("ui.widgets.last30Days")}</small>
              </span>
              <BarSeries
                name={t("ui.widgets.latestResults.filesDeliveredOver30Days")}
                points={points}
                unit="count"
                values="none"
                height={36}
                ticks="none"
              />
            </div>
          )}
        </>
      )}
      {ready && variant !== "cover-shelf" && (
        <>
          {!(atLeast && reviewCount === 0) && (
            <p className={styles.lead} dir="auto">
              {t(
                atLeast
                  ? "ui.widgets.latestResults.toReviewAtLeast"
                  : "ui.widgets.latestResults.toReview",
                { count: reviewCount },
              )}
              {waiting && (
                <>
                  {" "}
                  <span>{waiting}</span>
                </>
              )}
            </p>
          )}
          <div className={isLarge ? styles.large : undefined}>
            {hasCards && (
              <ul
                key={activeOrder}
                role="list"
                aria-label={t("ui.widgets.latestResults.deliveredResults")}
                className={isLarge ? styles.mosaic : styles.shelf}
              >
                {displayed.map((result) => (
                  <li key={result.id}>
                    <ResultCard result={result} />
                  </li>
                ))}
              </ul>
            )}
            {points && <Arrivals points={points} />}
          </div>
        </>
      )}
    </WidgetFrame>
  );
}
