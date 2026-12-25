"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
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
import { FileShelf } from "../../files/file-shelf";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import styles from "./latest-results.module.css";

const title = "Latest results";
const arrivalsTitle = "Results that arrived, last 30 days";
const orders = [
  { value: "newest-delivered", label: "Newest delivered" },
  { value: "for-me-first", label: "For me first" },
  { value: "by-space", label: "By space" },
] as const;
const countWords = [
  "No",
  "One",
  "Two",
  "Three",
  "Four",
  "Five",
  "Six",
  "Seven",
  "Eight",
];
export const latestResultsSizeLimits = { S: 3, M: 5, L: 8, phone: 5 };
const number = new Intl.NumberFormat("en-US");
const dayLabel = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const dayMs = 86_400_000;

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type LatestResultsOrder = (typeof orders)[number]["value"];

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

function ResultCard({ result }: { result: LatestResult }) {
  const { title, file, agent, age, review, goal, href } = result;

  return (
    <a className={styles.result} href={href}>
      <span className={styles.previewWell}>
        <FileThumbnail
          className={styles.preview}
          preview={fallbackPreview(file)}
        />
      </span>
      <VisuallyHidden>Open </VisuallyHidden>
      <b className={styles.resultTitle} dir="auto">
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
): BarSeriesPoint[] {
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
      label: dayLabel.format(date),
      value: counts.get(id) ?? 0,
      incomplete: index === 29,
    };
  });
}

export function Arrivals({ points }: { points: readonly BarSeriesPoint[] }) {
  const t = useTranslations();
  const total = points.reduce((sum, point) => sum + point.value, 0);

  return (
    <Figure
      className={styles.arrivalsFigure}
      name={arrivalsTitle}
      takeaway={`${number.format(total)} in 30 days.`}
      continuation={`${number.format(points.at(-1)?.value ?? 0)} so far today.`}
      table={barSeriesTable(t, points, {
        caption: arrivalsTitle,
        unit: "count",
        valueColumn: "Results",
      })}
    >
      <BarSeries
        className={styles.arrivals}
        name="Results per day"
        points={points}
        unit="count"
        values="peak"
      />
    </Figure>
  );
}

function waitingOnYou(count: number, atLeast?: boolean) {
  // What a partial list leaves out may still wait on the reader.
  if (count === 0) return atLeast ? null : "Nothing waits on you.";
  const word = countWords[count] ?? number.format(count);
  const some = atLeast ? `At least ${word.toLowerCase()}` : word;
  return `${some} wait${count === 1 ? "s" : ""} on you.`;
}

export function LatestResultsSample() {
  return (
    <span className={styles.sample}>
      <span className={styles.sampleTiles}>
        <span>Deck</span>
        <span>Sheet</span>
        <span>Link</span>
      </span>
      <b>Sample</b>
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
  const format = useFormats();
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
  const empty = {
    kind: "empty",
    message: "No results yet",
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
            aria-label={`See all · ${title}`}
            onClick={seeAll.onClick}
            render={seeAll.href ? <a href={seeAll.href} /> : undefined}
          >
            See all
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
                spaceId === undefined ? "See all results" : "See all in Files",
            }
          : undefined
      }
    >
      {ready && variant === "cover-shelf" && (
        <>
          {hasCards && (
            <FileShelf
              title="Latest results"
              variant="deliveries"
              items={displayed.map((result) => ({
                id: result.id,
                title: result.title,
                preview: fallbackPreview(result.file),
                author: <AgentMark {...result.agent} nested />,
                state: result.review === "to-review" ? "To review" : undefined,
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
          )}
          {points && hasArrivals && (
            <div className={styles.fileArrivals}>
              <span>
                Files delivered <small>Last 30 days</small>
              </span>
              <BarSeries
                name="Files delivered over 30 days"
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
              {atLeast && "At least "}
              {number.format(reviewCount)} to review.{" "}
              <span>{waitingOnYou(myCount, atLeast)}</span>
            </p>
          )}
          <div className={isLarge ? styles.large : undefined}>
            {hasCards && (
              <ul
                key={activeOrder}
                role="list"
                aria-label="Delivered results"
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
