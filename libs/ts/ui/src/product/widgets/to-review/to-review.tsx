"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { Archive, Eye, FileSpreadsheet, FileText } from "lucide-react";
import { Icon } from "../../../icon";
import {
  AgeHistogram,
  ageHistogramTable,
  ageHistogramWords,
  countWaitAges,
} from "../../../patterns/age-histogram";
import {
  BarList,
  barListTable,
  type BarListRow,
} from "../../../patterns/bar-list";
import { Figure } from "../../../patterns/figure";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { Button } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import styles from "./to-review.module.css";

const title = "To review";
const ageName = "To review, by wait";
const goalsName = "To review, by goal";
const sizeLimits = { S: 3, M: 5, L: 8, phone: 3 };
const minutesPerDay = 24 * 60;
const number = new Intl.NumberFormat("en-US");

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

type ReviewResultDetails = {
  id: string;
  taskKey: string;
  title: string;
  spaceId: string;
  goal: { id: string; name: string };
  agentName: string;
  file: {
    kind: string;
    facts: string;
    preview?: FileThumbnailPreview;
  };
  /** Minutes elapsed at the same reporting time for every result. */
  ageMinutes: number;
};

export type ToReviewPendingResult = ReviewResultDetails & {
  review: "to-review";
  waitsOn: { id: string; name: string };
  reviewHref?: string;
};

export type ToReviewResult =
  | ToReviewPendingResult
  | (ReviewResultDetails & {
      review: Exclude<StatusState<"review">, "to-review">;
    });

export type ToReviewProps = Omit<
  WidgetFrameProps,
  | "children"
  | "title"
  | "icon"
  | "seeAll"
  | "footer"
  | "loadingPlaceholder"
  | "results"
> & {
  /** Results the reader can see, before applying the saved scope. */
  results: readonly ToReviewResult[];
  readerId: string;
  /** Omit on Home. Space context always stays within this Space. */
  spaceId?: string;
  /** Saved Space IDs on Home, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  /** Open the assigned result for review. Takes precedence over its review link. */
  onReview?: (result: ToReviewPendingResult) => void;
  seeAll?: Destination;
};

function ageLabel(minutes: number) {
  if (minutes < 1) return "now";
  if (minutes < 60) return `${number.format(Math.round(minutes))} min`;
  if (minutes < minutesPerDay)
    return `${number.format(Math.floor(minutes / 60))} h`;
  return `${number.format(Math.floor(minutes / minutesPerDay))} d`;
}

function ResultMeta({
  result,
  phone,
}: {
  result: ToReviewPendingResult;
  phone?: boolean;
}) {
  return (
    <p className={styles.meta}>
      <span>{result.taskKey}</span>
      {!phone && <span>{result.agentName.trim().split(/\s+/u)[0]}</span>}
      <span>{ageLabel(result.ageMinutes)}</span>
    </p>
  );
}

function ReviewAction({
  result,
  assigned,
  onReview,
}: {
  result: ToReviewPendingResult;
  assigned: boolean;
  onReview?: ToReviewProps["onReview"];
}) {
  if (!assigned) {
    return (
      <StatusLabel
        className={styles.waiting}
        object="request"
        state="waiting"
        who={result.waitsOn.name}
        title={result.waitsOn.name}
      />
    );
  }

  return (
    <Button
      className={styles.review}
      size="sm"
      aria-label={`Review ${result.title}`}
      disabled={!onReview && !result.reviewHref}
      onClick={
        onReview
          ? () => {
              onReview(result);
            }
          : undefined
      }
      render={
        !onReview && result.reviewHref ? (
          <a href={result.reviewHref} />
        ) : undefined
      }
    >
      Review
    </Button>
  );
}

function Shelf({
  results,
  readerId,
  showActions,
  onReview,
}: {
  results: readonly ToReviewPendingResult[];
  readerId: string;
  showActions: boolean;
  onReview?: ToReviewProps["onReview"];
}) {
  return (
    <ul
      className={styles.shelf}
      role="list"
      tabIndex={0}
      aria-label="Results to review"
    >
      {results.map((result) => (
        <li className={styles.result} key={result.id}>
          <span className={styles.previewWell}>
            <FileThumbnail
              className={styles.preview}
              aria-label={
                result.file.preview
                  ? undefined
                  : `${result.file.kind}, ${result.file.facts}`
              }
              preview={
                result.file.preview ?? {
                  kind: "kind",
                  icon: Archive,
                  extension: result.file.kind,
                  size: result.file.facts,
                }
              }
            />
          </span>
          <p className={styles.cardTitle} title={result.title} dir="auto">
            {result.title}
          </p>
          <ResultMeta result={result} />
          {showActions && (
            <ReviewAction
              result={result}
              assigned={result.waitsOn.id === readerId}
              onReview={onReview}
            />
          )}
        </li>
      ))}
    </ul>
  );
}

function PhoneResults({
  results,
  readerId,
  onReview,
}: {
  results: readonly ToReviewPendingResult[];
  readerId: string;
  onReview?: ToReviewProps["onReview"];
}) {
  return (
    <ul className={styles.rows} role="list" aria-label="Results to review">
      {results.map((result) => (
        <li className={styles.row} key={result.id}>
          <span className={styles.tile} aria-hidden="true">
            <Icon
              icon={
                result.file.kind === "Markdown" ? FileText : FileSpreadsheet
              }
            />
          </span>
          <div className={styles.rowText}>
            <p className={styles.rowTitle} dir="auto">
              {result.title}
            </p>
            <ResultMeta result={result} phone />
          </div>
          <ReviewAction
            result={result}
            assigned={result.waitsOn.id === readerId}
            onReview={onReview}
          />
        </li>
      ))}
    </ul>
  );
}

function WaitHistory({
  counts,
  words,
}: {
  counts: ReturnType<typeof countWaitAges>;
  words: string;
}) {
  const t = useTranslations();
  return (
    <Figure
      name="To review, by how long each has waited"
      takeaway={words}
      table={ageHistogramTable(t, counts, "Results")}
    >
      <AgeHistogram counts={counts} name={ageName} height={64} />
    </Figure>
  );
}

function ByGoal({ results }: { results: readonly ToReviewPendingResult[] }) {
  const t = useTranslations();
  const format = useFormats();
  const goals = new Map<string, BarListRow>();
  for (const { goal } of results) {
    const value = (goals.get(goal.id)?.value ?? 0) + 1;
    goals.set(goal.id, { id: goal.id, label: goal.name, value });
  }
  const rows = Array.from(goals.values()).sort(
    (a, b) =>
      (b.value ?? 0) - (a.value ?? 0) || format.compare(a.label, b.label),
  );
  const first = rows[0];
  if (!first) return null;

  return (
    <Figure
      name={goalsName}
      takeaway={`${first.label} has the most, ${number.format(first.value ?? 0)}.`}
      table={barListTable(t, rows, {
        caption: goalsName,
        rowColumn: "Goal",
        valueColumn: "Results",
      })}
    >
      <BarList rows={rows} name="To review by goal" />
    </Figure>
  );
}

function ReviewResults({
  results,
  readerId,
  size,
  onReview,
}: {
  results: readonly ToReviewPendingResult[];
  readerId: string;
  size: NonNullable<ToReviewProps["size"]>;
  onReview?: ToReviewProps["onReview"];
}) {
  const t = useTranslations();
  const isAssigned = ({ waitsOn }: ToReviewPendingResult) =>
    waitsOn.id === readerId;
  const myCount = results.filter(isAssigned).length;
  const cards = [...results]
    .sort(
      (a, b) =>
        Number(isAssigned(b)) - Number(isAssigned(a)) ||
        b.ageMinutes - a.ageMinutes,
    )
    .slice(0, sizeLimits[size]);
  const oldest = ageLabel(
    results.reduce((max, result) => Math.max(max, result.ageMinutes), 0),
  );
  const counts = countWaitAges(results.map(({ ageMinutes }) => ageMinutes));
  const words = ageHistogramWords(t, counts, oldest);
  const [oldestWords] = words.split(" · ");
  const waitHistory = <WaitHistory counts={counts} words={words} />;

  if (size === "phone") {
    return (
      <>
        <AgeHistogram
          counts={counts}
          name={ageName}
          variant="compact"
          oldest={oldest}
        />
        <PhoneResults results={cards} readerId={readerId} onReview={onReview} />
      </>
    );
  }

  const shelf = (
    <Shelf
      results={cards}
      readerId={readerId}
      showActions={size !== "S"}
      onReview={onReview}
    />
  );
  const count = results.length;
  return (
    <>
      <p className={styles.lead} dir="auto">
        {number.format(count)} {count === 1 ? "result" : "results"} to review.{" "}
        <span>
          {number.format(myCount)} wait on you · {oldestWords}
        </span>
      </p>
      {size === "M" ? (
        <div className={styles.medium}>
          {waitHistory}
          {shelf}
        </div>
      ) : (
        shelf
      )}
      {size === "L" && (
        <div className={styles.large}>
          {waitHistory}
          <ByGoal results={results} />
        </div>
      )}
    </>
  );
}

export function ToReview({
  results,
  readerId,
  spaceId,
  scopeIds,
  onReview,
  seeAll,
  size = "M",
  state,
  className,
  cardClassName,
  ...frameProps
}: ToReviewProps) {
  const pending = results.filter(
    (result): result is ToReviewPendingResult =>
      result.review === "to-review" &&
      (spaceId === undefined
        ? !scopeIds?.length || scopeIds.includes(result.spaceId)
        : result.spaceId === spaceId),
  );
  const count = pending.length;
  const empty = {
    kind: "empty",
    message: "Nothing waiting for review",
  } as const;
  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : count === 0 &&
            (!state || state.kind === "ready" || state.kind === "stale")
          ? empty
          : state;
  const ready =
    count > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");

  return (
    <WidgetFrame
      {...frameProps}
      className={cx(styles.frame, className)}
      cardClassName={cx(styles.card, cardClassName)}
      size={size}
      title={title}
      icon={Eye}
      state={frameState}
      seeAll={
        seeAll && ready
          ? { ...seeAll, label: `See all ${number.format(count)} in Files` }
          : undefined
      }
    >
      {ready && (
        <ReviewResults
          results={pending}
          readerId={readerId}
          size={size}
          onReview={onReview}
        />
      )}
    </WidgetFrame>
  );
}
