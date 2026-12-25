"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { CheckCheck, FileText } from "lucide-react";
import { useState } from "react";
import { BarSeries, barSeriesTable } from "../../../patterns/bar-series";
import { Figure } from "../../../patterns/figure";
import { StatFigure } from "../../../patterns/stat-figure";
import { calendarDay } from "../../../patterns/timeline-chart";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { cx } from "../../../styles/cx";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import { GoalStatusProgress } from "../../goals/goal-status";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { StatusLabel } from "../../shared/status-label";
import {
  doneLatelyScope,
  doneLatelySeries,
  doneLatelyTotals,
  doneLatelyWeek,
  formatDoneLatelyDay,
  isDoneLatelyHidden,
  type DoneLatelyVisibilityInput,
} from "./done-lately-data";
import styles from "./done-lately.module.css";

const title = "Done lately";
const emptyMessage = "Nothing achieved this week";
const trendName = "Results accepted, last 8 weeks";
const orders = [
  { value: "newest", label: "Newest" },
  { value: "by-space", label: "By space" },
] as const;
const number = new Intl.NumberFormat("en-US");

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

type DoneLatelyRow = {
  id: string;
  title: string;
  space: { id: string; name: string };
  agent?: Pick<AgentMarkProps, "name" | "letter" | "tone">;
};

export type DoneLatelyGoal = DoneLatelyRow & {
  /** ISO calendar date of achievement in the reader's time zone. */
  achievedOn: string;
  checks: number;
};

export type DoneLatelyResult = DoneLatelyRow & {
  /** ISO calendar date of acceptance in the reader's time zone. */
  acceptedOn: string;
  acceptedBy: string;
  file: { kind: string; facts: string; preview?: FileThumbnailPreview };
};

export type DoneLatelyOrder = (typeof orders)[number]["value"];

export type DoneLatelyProps = Omit<
  WidgetFrameProps,
  | "title"
  | "icon"
  | "children"
  | "footer"
  | "seeAll"
  | "loadingPlaceholder"
  | "results"
> &
  DoneLatelyVisibilityInput & {
    /** Authorized row samples in caller order, separate from the full totals. */
    goals: readonly DoneLatelyGoal[];
    results: readonly DoneLatelyResult[];
    /** Keep an empty frame while editing a saved layout. */
    showEmpty?: boolean;
    order?: DoneLatelyOrder;
    defaultOrder?: DoneLatelyOrder;
    onOrderChange?: (order: DoneLatelyOrder) => void;
    seeAll?: Destination;
  };

function item(count: number, singular: string, plural: string) {
  return {
    value: count > 99 ? "99+" : number.format(count),
    label: count === 1 ? singular : plural,
  };
}

function WeekCounts({
  goalsAchieved,
  resultsAccepted,
  stale,
}: ReturnType<typeof doneLatelyTotals> & { stale: boolean }) {
  const goals = item(goalsAchieved, "goal achieved", "goals achieved");
  const results = item(resultsAccepted, "result accepted", "results accepted");
  return (
    <StatFigure
      className={styles.pair}
      name={`${number.format(goalsAchieved)} ${goals.label}, ${number.format(resultsAccepted)} ${results.label}`}
      variant="pair"
      comparison="This week, since Monday"
      items={[goals, results]}
      data-muted={stale || undefined}
    />
  );
}

function AchievedGoal({ goal }: { goal: DoneLatelyGoal }) {
  return (
    <div className={styles.goal}>
      <div className={styles.goalText}>
        <p className={styles.goalTitle} dir="auto">
          {goal.title}
        </p>
        <p className={styles.byline}>
          {goal.space.name} · achieved{" "}
          <time dateTime={goal.achievedOn}>
            {formatDoneLatelyDay(calendarDay(goal.achievedOn))}
          </time>
          {goal.agent && (
            <>
              <span className={styles.separator} aria-hidden="true">
                {" "}
                ·{" "}
              </span>
              <AgentMark className={styles.agent} {...goal.agent} />
            </>
          )}
        </p>
      </div>
      <StatusLabel object="goal" state="achieved" />
      <GoalStatusProgress
        checks={{ passed: goal.checks, failed: 0, total: goal.checks }}
      />
    </div>
  );
}

function AcceptedResult({ result }: { result: DoneLatelyResult }) {
  const { title, agent, file, acceptedBy, acceptedOn } = result;
  const reviewer = acceptedBy.trim().split(/\s+/u)[0];
  return (
    <div className={styles.result}>
      <FileThumbnail
        className={styles.preview}
        preview={
          file.preview ?? {
            kind: "kind",
            icon: FileText,
            extension: file.kind,
            size: file.facts,
          }
        }
      />
      <div className={styles.resultText}>
        <p className={styles.resultTitle} dir="auto">
          {title}
        </p>
        <p className={styles.byline}>
          {agent && <AgentMark className={styles.agent} {...agent} />}
          {agent && (
            <span className={styles.separator} aria-hidden="true">
              {" "}
              ·{" "}
            </span>
          )}
          <span title={acceptedBy}>accepted by {reviewer}</span>
          <span className={styles.separator} aria-hidden="true">
            {" "}
            ·{" "}
          </span>
          <time dateTime={acceptedOn}>
            {formatDoneLatelyDay(calendarDay(acceptedOn))}
          </time>
        </p>
      </div>
      <StatusLabel object="review" state="accepted" />
    </div>
  );
}

function DoneRows({
  input,
  limit,
  order,
}: {
  input: DoneLatelyProps;
  limit: number;
  order: DoneLatelyOrder;
}) {
  const format = useFormats();
  const { start, end } = doneLatelyWeek(input.today);
  const inScope = doneLatelyScope(input.scopeIds);
  const thisWeek = (date: string, spaceId: string) => {
    const day = calendarDay(date);
    return (
      Number.isInteger(day) && day >= start && day <= end && inScope(spaceId)
    );
  };
  const rows = [
    ...input.goals.flatMap((goal) =>
      thisWeek(goal.achievedOn, goal.space.id)
        ? [
            {
              key: `goal-${goal.id}`,
              space: goal.space.name,
              content: <AchievedGoal goal={goal} />,
            },
          ]
        : [],
    ),
    ...input.results.flatMap((result) =>
      thisWeek(result.acceptedOn, result.space.id)
        ? [
            {
              key: `result-${result.id}`,
              space: result.space.name,
              content: <AcceptedResult result={result} />,
            },
          ]
        : [],
    ),
  ].slice(0, limit);
  // Group the displayed sample without promoting rows outside the size's cap.
  if (order === "by-space")
    rows.sort((a, b) => format.compare(a.space, b.space));
  return (
    <ul
      className={styles.rows}
      aria-label="Achievements and accepted results"
      role="list"
    >
      {rows.map(({ key, content }) => (
        <li key={key}>{content}</li>
      ))}
    </ul>
  );
}

export function DoneLatelyFigure({
  input,
  current = doneLatelyTotals(input).resultsAccepted,
  stale = false,
  compact = false,
}: {
  input: DoneLatelyVisibilityInput;
  compact?: boolean;
  current?: number;
  stale?: boolean;
}) {
  const t = useTranslations();
  const points = doneLatelySeries(input);
  const average =
    points.reduce((sum, { value }) => sum + value, 0) / points.length;
  const averageLabel = average.toFixed(1);
  const comparison =
    current === average
      ? `Matches the ${averageLabel} weekly average.`
      : `${current > average ? "Above" : "Below"} the ${averageLabel} weekly average.`;
  return (
    <Figure
      className={styles.trend}
      name={trendName}
      takeaway={compact ? undefined : `${number.format(current)} this week.`}
      continuation={compact ? undefined : comparison}
      data-muted={stale || undefined}
      table={
        compact
          ? undefined
          : barSeriesTable(t, points, {
              caption: trendName,
              unit: "count",
              latestLabel: "this week",
              periodColumn: "Week",
              valueColumn: "Accepted",
            })
      }
    >
      <BarSeries
        className={styles.bars}
        name="Results accepted per week"
        points={points}
        unit="count"
        average={compact ? undefined : average}
        values={compact ? "none" : "all"}
        ticks={compact ? "ends" : "auto"}
        height={compact ? 28 : undefined}
        latestLabel="this week"
      />
    </Figure>
  );
}

export function DoneLately(input: DoneLatelyProps) {
  const {
    goals,
    results,
    weeks,
    today,
    scopeIds,
    showEmpty = false,
    order,
    defaultOrder = "newest",
    onOrderChange,
    seeAll,
    menu,
    size = "M",
    state,
    cardClassName,
    ...frameProps
  } = input;
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const boardOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const visibility = { weeks, today, scopeIds, state };

  const hidden = isDoneLatelyHidden(visibility);
  if (hidden && !showEmpty) return null;

  const compact = size === "S" || size === "phone";
  const stale = state?.kind === "stale";
  const frameState = hidden
    ? { kind: "empty" as const, message: emptyMessage, illustration: false }
    : state?.kind === "loading"
      ? { shape: "stat" as const, ...state }
      : state;
  const totals = doneLatelyTotals(visibility);
  const showBody = !hidden && (!state || state.kind === "ready" || stale);

  return (
    <WidgetFrame
      {...frameProps}
      cardClassName={cx(styles.card, cardClassName)}
      size={size}
      title={title}
      icon={CheckCheck}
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
        !hidden && seeAll
          ? { ...seeAll, label: "See all this week" }
          : undefined
      }
    >
      {showBody &&
        (totals.goalsAchieved > 0 || totals.resultsAccepted > 0 ? (
          <div className={styles.body}>
            <WeekCounts {...totals} stale={stale} />
            {!compact && (
              <div className={size === "L" ? styles.large : undefined}>
                <DoneRows
                  input={{ ...visibility, goals, results }}
                  limit={size === "L" ? 8 : 5}
                  order={activeOrder}
                />
                {size === "L" && (
                  <DoneLatelyFigure
                    input={visibility}
                    current={totals.resultsAccepted}
                    stale={stale}
                  />
                )}
              </div>
            )}
          </div>
        ) : (
          <p className={styles.empty}>{emptyMessage}</p>
        ))}
    </WidgetFrame>
  );
}
