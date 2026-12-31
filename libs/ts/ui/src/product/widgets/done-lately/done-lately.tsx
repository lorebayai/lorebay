"use client";

import { personFirstName } from "../../shared/person-initials";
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

const orderValues = ["newest", "by-space"] as const;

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

export type DoneLatelyOrder = (typeof orderValues)[number];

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

function WeekCounts({
  goalsAchieved,
  resultsAccepted,
  stale,
}: ReturnType<typeof doneLatelyTotals> & { stale: boolean }) {
  const t = useTranslations();
  const format = useFormats();
  const formatValue = (count: number) =>
    count > 99
      ? t("ui.homeOnlyWidgets.doneLately.overCap", { max: 99 })
      : format.number(count);
  const goals =
    goalsAchieved !== undefined
      ? {
          value: formatValue(goalsAchieved),
          label: t("ui.homeOnlyWidgets.doneLately.goalsAchieved", {
            count: goalsAchieved,
          }),
        }
      : undefined;
  const results = {
    value: formatValue(resultsAccepted),
    label: t("ui.homeOnlyWidgets.doneLately.resultsAccepted", {
      count: resultsAccepted,
    }),
  };
  if (!goals) {
    return (
      <StatFigure
        className={styles.pair}
        name={results.label}
        value={results.value}
        label={results.label}
        comparison={t("ui.homeOnlyWidgets.doneLately.thisWeekSinceMonday")}
        data-muted={stale || undefined}
      />
    );
  }
  return (
    <StatFigure
      className={styles.pair}
      name={t("ui.homeOnlyWidgets.doneLately.weekCountsName", {
        goalsCount: goalsAchieved ?? 0,
        resultsCount: resultsAccepted,
      })}
      variant="pair"
      comparison={t("ui.homeOnlyWidgets.doneLately.thisWeekSinceMonday")}
      items={[goals, results]}
      data-muted={stale || undefined}
    />
  );
}

function AchievedGoal({ goal }: { goal: DoneLatelyGoal }) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <div className={styles.goal}>
      <div className={styles.goalText}>
        <p className={styles.goalTitle} dir="auto">
          {goal.title}
        </p>
        <p className={styles.byline}>
          {t.rich("ui.homeOnlyWidgets.doneLately.goalByline", {
            space: goal.space.name,
            time: () => (
              <time dateTime={goal.achievedOn}>
                {formatDoneLatelyDay(
                  calendarDay(goal.achievedOn),
                  format.locale,
                )}
              </time>
            ),
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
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
  const t = useTranslations();
  const format = useFormats();
  const { title, agent, file, acceptedBy, acceptedOn } = result;
  const reviewer = personFirstName(acceptedBy);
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
          <span title={acceptedBy}>
            {t.rich("ui.homeOnlyWidgets.doneLately.acceptedBy", {
              name: reviewer,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
          <span className={styles.separator} aria-hidden="true">
            {" "}
            ·{" "}
          </span>
          <time dateTime={acceptedOn}>
            {formatDoneLatelyDay(calendarDay(acceptedOn), format.locale)}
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
  const t = useTranslations();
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
      aria-label={t("ui.homeOnlyWidgets.doneLately.rowsLabel")}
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
  const format = useFormats();
  const trendName = t("ui.homeOnlyWidgets.doneLately.trendName");
  const latestLabel = t("ui.homeOnlyWidgets.doneLately.latestLabel");
  const points = doneLatelySeries(input, format.locale, (date) =>
    t("ui.homeOnlyWidgets.doneLately.weekOf", { date }),
  );
  const average =
    points.reduce((sum, { value }) => sum + value, 0) / points.length;
  const averageLabel = format.number(average, {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  const comparison =
    current === average
      ? t("ui.homeOnlyWidgets.doneLately.matchesAverage", {
          average: averageLabel,
        })
      : current > average
        ? t("ui.homeOnlyWidgets.doneLately.aboveAverage", {
            average: averageLabel,
          })
        : t("ui.homeOnlyWidgets.doneLately.belowAverage", {
            average: averageLabel,
          });
  return (
    <Figure
      className={styles.trend}
      name={trendName}
      takeaway={
        compact
          ? undefined
          : t("ui.homeOnlyWidgets.doneLately.thisWeekCount", { count: current })
      }
      continuation={compact ? undefined : comparison}
      data-muted={stale || undefined}
      table={
        compact
          ? undefined
          : barSeriesTable(t, points, {
              caption: trendName,
              unit: "count",
              latestLabel,
              periodColumn: t("ui.homeOnlyWidgets.doneLately.weekColumn"),
              valueColumn: t("ui.homeOnlyWidgets.doneLately.acceptedColumn"),
            })
      }
    >
      <BarSeries
        className={styles.bars}
        name={t("ui.homeOnlyWidgets.doneLately.barsName")}
        points={points}
        unit="count"
        average={compact ? undefined : average}
        values={compact ? "none" : "all"}
        ticks={compact ? "ends" : "auto"}
        height={compact ? 28 : undefined}
        latestLabel={latestLabel}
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
  const t = useTranslations();
  const orders = [
    {
      value: "newest" as const,
      label: t("ui.homeOnlyWidgets.doneLately.orderNewest"),
    },
    {
      value: "by-space" as const,
      label: t("ui.homeOnlyWidgets.doneLately.orderBySpace"),
    },
  ];
  const emptyMessage = t("ui.homeOnlyWidgets.doneLately.empty");
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const boardOrder = orderValues.find((value) => value === menu?.order?.value);
  const activeOrder = boardOrder ?? order ?? localOrder;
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
      title={t("ui.homeOnlyWidgets.doneLately.title")}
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
          ? { ...seeAll, label: t("ui.homeOnlyWidgets.doneLately.seeAll") }
          : undefined
      }
    >
      {showBody &&
        ((totals.goalsAchieved ?? 0) > 0 || totals.resultsAccepted > 0 ? (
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
