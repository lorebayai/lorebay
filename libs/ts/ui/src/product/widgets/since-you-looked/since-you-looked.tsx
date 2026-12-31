"use client";

import { personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { History } from "lucide-react";
import { useState } from "react";
import {
  BarList,
  barListTable,
  type BarListRow,
} from "../../../patterns/bar-list";
import { Figure } from "../../../patterns/figure";
import { StackedBar } from "../../../patterns/stacked-bar";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSize,
} from "../../../patterns/widget-frame";
import { Tile } from "../../../primitives/tile";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { CheckPipsLegend } from "../../goals/check-pips";
import {
  GoalStatusProgress,
  type GoalStatusData,
} from "../../goals/goal-status";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { StatusLabel } from "../../shared/status-label";
import { nothingNewText } from "../goals/home-content";
import styles from "./since-you-looked.module.css";

const kindMeta = [
  {
    id: "goal",
    count: "ui.spaceOverview.sinceYouLooked.kindGoal",
    compact: "ui.spaceOverview.sinceYouLooked.compactGoal",
    heading: "ui.spaceOverview.sinceYouLooked.kindHeadingGoal",
  },
  {
    id: "result",
    count: "ui.spaceOverview.sinceYouLooked.kindResult",
    compact: "ui.spaceOverview.sinceYouLooked.compactResult",
    heading: "ui.spaceOverview.sinceYouLooked.kindHeadingResult",
  },
  {
    id: "answer",
    count: "ui.spaceOverview.sinceYouLooked.kindAnswer",
    compact: "ui.spaceOverview.sinceYouLooked.compactAnswer",
    heading: "ui.spaceOverview.sinceYouLooked.kindHeadingAnswer",
  },
  {
    id: "knowledge",
    count: "ui.spaceOverview.sinceYouLooked.kindKnowledge",
    compact: "ui.spaceOverview.sinceYouLooked.compactKnowledge",
    heading: "ui.spaceOverview.sinceYouLooked.kindHeadingKnowledge",
  },
  {
    id: "people-and-live-views",
    count: "ui.spaceOverview.sinceYouLooked.kindPeopleAndLiveViews",
    compact: "ui.spaceOverview.sinceYouLooked.compactPeopleAndLiveViews",
    heading: "ui.spaceOverview.sinceYouLooked.kindHeadingPeopleAndLiveViews",
  },
] as const;
const limits = { S: 3, M: 3, L: 3, phone: 3 };
const healthRank = { off: 0, risk: 1, on: 2 } as const;

export type SinceYouLookedKind = (typeof kindMeta)[number]["id"];
export type SinceYouLookedOrder = "most-change" | "by-kind";
/** Unseen changes by kind. Counts are nonnegative whole numbers. */
export type SinceYouLookedCounts = Readonly<
  Partial<Record<SinceYouLookedKind, number>>
>;
export type SinceYouLookedSpace = { id: string; name: string };
type UpdateAuthor = Pick<AgentMarkProps, "name" | "letter" | "tone">;
export type SinceYouLookedUpdate =
  | { author: UpdateAuthor; text: string; age: string }
  | { noUpdateSince: string };

export interface SinceYouLookedChange {
  id: string;
  name: string;
  counts: SinceYouLookedCounts;
  update?: SinceYouLookedUpdate;
}
export interface SinceYouLookedSpaceChanges extends SinceYouLookedChange {
  /** Goal rows for a fixed Space's M and L view, including unassigned changes. */
  goals?: readonly SinceYouLookedChange[];
}
export interface SinceYouLookedCurrentGoal {
  id: string;
  status: Pick<GoalStatusData, "name" | "due" | "checks" | "reason"> & {
    state: keyof typeof healthRank;
  };
  agent?: UpdateAuthor;
  waitingFor?: string;
  /** Pair with viewerId to determine whether the request waits on the reader. */
  waitingForId?: string;
}
export interface SinceYouLookedFirstVisit {
  space: SinceYouLookedSpace;
  goals: readonly SinceYouLookedCurrentGoal[];
  /** Used for comparison when neither the reader nor the recipient has an ID. */
  viewer?: string;
  viewerId?: string;
}

export type SinceYouLookedProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  changes: readonly SinceYouLookedSpaceChanges[];
  /** Fixed subject. Without it, the breakdown groups Home changes by space. */
  space?: SinceYouLookedSpace;
  /** Saved Home space filter. An empty list includes all spaces. */
  scopeIds?: readonly string[];
  /** Present before the reader has any counted history. */
  firstVisit?: SinceYouLookedFirstVisit;
  defaultOrder?: SinceYouLookedOrder;
  /** Orders offered. With fewer than two there is no order menu. */
  orders?: readonly SinceYouLookedOrder[];
  seeAll?:
    { href: string; onClick?: never } | { onClick: () => void; href?: never };
};

function hasChanges({ counts }: SinceYouLookedChange) {
  return Object.values(counts).some((value) => value > 0);
}

function kindParts(t: Translate, counts: SinceYouLookedCounts) {
  return kindMeta.map(({ id, count, compact }) => {
    const value = counts[id] ?? 0;
    return {
      id,
      value,
      compact,
      label: t(count, { count: value }),
    };
  });
}

function updateDetail(
  t: Translate,
  update: SinceYouLookedUpdate,
): NonNullable<BarListRow["detail"]> {
  if ("noUpdateSince" in update) {
    const text = t("ui.spaceOverview.sinceYouLooked.noUpdateSince", {
      since: update.noUpdateSince,
    });
    return { content: <span className={styles.update}>{text}</span>, text };
  }
  const quote = t("ui.spaceOverview.sinceYouLooked.quotedUpdate", {
    text: update.text,
  });
  return {
    text: t("ui.spaceOverview.sinceYouLooked.updateText", {
      author: `\u2068${update.author.name}\u2069`,
      quote,
      age: update.age,
    }),
    content: (
      <span className={styles.update}>
        <Tile
          letter={update.author.letter ?? personInitials(update.author.name, 1)}
          tone={update.author.tone}
          size="sm"
          className={styles.updateMark}
        />
        <VisuallyHidden>
          {t("ui.spaceOverview.sinceYouLooked.updateAuthorPrefix", {
            author: `\u2068${update.author.name}\u2069`,
          })}
        </VisuallyHidden>
        <span className={styles.quote}>{quote}</span>
        <small>{update.age}</small>
      </span>
    ),
  };
}

function changeRows(
  t: Translate,
  changes: readonly SinceYouLookedChange[],
  byKind: boolean,
  showUpdates: boolean,
  limit: number,
): BarListRow[] {
  const rows = byKind
    ? kindMeta.map(({ id, heading }) => ({
        id,
        label: t(heading),
        segments: changes.map((row) => ({
          id: row.id,
          label: row.name,
          value: row.counts[id] ?? 0,
        })),
      }))
    : changes.map(({ id, name, counts, update }) => ({
        id,
        label: name,
        segments: kindParts(t, counts),
        detail: showUpdates && update ? updateDetail(t, update) : undefined,
      }));

  return rows
    .map((row) => ({
      ...row,
      value: row.segments.reduce((total, { value }) => total + value, 0),
    }))
    .filter(({ value }) => value > 0)
    .sort((a, b) => b.value - a.value)
    .slice(0, limit);
}

function ChangeBody({
  changes,
  size,
  space,
  byKind,
}: {
  changes: readonly SinceYouLookedChange[];
  size: WidgetFrameSize;
  space?: SinceYouLookedSpace;
  byKind: boolean;
}) {
  const t = useTranslations();
  const parts = kindParts(
    t,
    Object.fromEntries(
      kindMeta.map(({ id }) => [
        id,
        changes.reduce((sum, row) => sum + (row.counts[id] ?? 0), 0),
      ]),
    ),
  );
  const total = parts.reduce((sum, { value }) => sum + value, 0);
  const summary = (
    <p className={styles.lead} dir="auto">
      {space
        ? t.rich("ui.spaceOverview.sinceYouLooked.summaryInSpace", {
            count: total,
            space: space.name,
            muted: (chunks) => <span>{chunks}</span>,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })
        : t.rich("ui.spaceOverview.sinceYouLooked.summaryInSpaces", {
            count: total,
            spaces: changes.length,
            muted: (chunks) => <span>{chunks}</span>,
          })}
    </p>
  );
  if (size === "S" || size === "phone") {
    return (
      <div className={styles.changes}>
        {summary}
        <div className={styles.compact}>
          <StackedBar
            name={t("ui.spaceOverview.sinceYouLooked.compactName")}
            legend={false}
            parts={parts.map(({ value, ...part }) => ({
              ...part,
              count: value,
            }))}
          />
          <div className={styles.legendClip}>
            <p className={styles.kindLegend}>
              {parts
                .filter(({ value }) => value > 0)
                .map(({ id, value, compact }) => (
                  <span key={id}>
                    {t.rich(compact, {
                      count: value,
                      b: (chunks) => <b>{chunks}</b>,
                    })}
                  </span>
                ))}
            </p>
          </div>
        </div>
      </div>
    );
  }

  const withUpdates = size === "L" && !byKind;
  const rows = changeRows(t, changes, byKind, withUpdates, limits[size]);
  const subject = t(
    byKind
      ? "ui.spaceOverview.sinceYouLooked.subjectKind"
      : space
        ? "ui.spaceOverview.sinceYouLooked.subjectGoal"
        : "ui.spaceOverview.sinceYouLooked.subjectSpace",
  );
  const caption = t(
    byKind
      ? "ui.spaceOverview.sinceYouLooked.captionKind"
      : space
        ? "ui.spaceOverview.sinceYouLooked.captionGoal"
        : "ui.spaceOverview.sinceYouLooked.captionSpace",
  );
  const figureName = t(
    byKind
      ? "ui.spaceOverview.sinceYouLooked.figureNameKind"
      : space
        ? "ui.spaceOverview.sinceYouLooked.figureNameGoal"
        : "ui.spaceOverview.sinceYouLooked.figureNameSpace",
    { label: `\u2068${rows[0]?.label ?? ""}\u2069` },
  );
  const table = barListTable(t, rows, {
    caption,
    rowColumn: subject,
    valueColumn: t("ui.spaceOverview.sinceYouLooked.valueColumn"),
  });

  return (
    <div className={styles.changes}>
      {summary}
      <Figure
        className={styles.chart}
        name={figureName}
        table={
          byKind
            ? table
            : {
                ...table,
                columns: table.columns.map((column) => {
                  const found = kindMeta.find(
                    ({ id }) => column.id === `segment:${id}`,
                  );
                  return {
                    ...column,
                    label: found ? t(found.count, { count: 2 }) : column.label,
                  };
                }),
              }
        }
      >
        <BarList
          name={caption}
          className={withUpdates ? styles.withUpdates : undefined}
          rows={rows}
        />
      </Figure>
    </div>
  );
}

function CurrentGoals({
  goals,
  viewer,
  viewerId,
  size,
}: Pick<SinceYouLookedFirstVisit, "goals" | "viewer" | "viewerId"> & {
  size: WidgetFrameSize;
}) {
  const t = useTranslations();
  const compact = size === "S" || size === "phone";
  const visible = [...goals]
    .sort((a, b) => healthRank[a.status.state] - healthRank[b.status.state])
    .slice(0, limits[size]);

  return (
    <>
      <ul className={styles.goals} role="list">
        {visible.map(({ id, status, agent, waitingFor, waitingForId }) => (
          <li key={id}>
            <div className={styles.goal}>
              <span className={styles.goalName}>{status.name}</span>
              <div className={styles.goalMeta}>
                <span>
                  {status.reason ??
                    t("ui.spaceOverview.sinceYouLooked.dueLabel", {
                      due: status.due,
                    })}
                </span>
                {!compact && agent && (
                  <AgentMark {...agent} className={styles.goalAgent} />
                )}
              </div>
            </div>
            <div className={styles.goalStates}>
              <StatusLabel object="goal" state={status.state} />
              {!compact && waitingFor && (
                <StatusLabel
                  object="request"
                  state="waiting"
                  who={waitingFor}
                  viewer={
                    viewerId === undefined && waitingForId === undefined
                      ? viewer
                      : viewerId !== undefined && viewerId === waitingForId
                        ? waitingFor.trim()
                        : undefined
                  }
                />
              )}
            </div>
            <GoalStatusProgress checks={status.checks} />
          </li>
        ))}
      </ul>
      <CheckPipsLegend
        className={styles.checkLegend}
        aria-label={t("ui.spaceOverview.sinceYouLooked.checkStatesLabel")}
      />
    </>
  );
}

export function SinceYouLooked({
  changes,
  space,
  scopeIds,
  firstVisit,
  defaultOrder = "most-change",
  orders,
  size = "M",
  state,
  menu,
  seeAll,
  className,
  cardClassName,
  ...frameProps
}: SinceYouLookedProps) {
  const t = useTranslations();
  const orderOptions = [
    {
      value: "most-change" as const,
      label: t("ui.spaceOverview.sinceYouLooked.orderMostChange"),
    },
    {
      value: "by-kind" as const,
      label: t("ui.spaceOverview.sinceYouLooked.orderByKind"),
    },
  ];
  const [localOrder, setOrder] = useState<SinceYouLookedOrder>(defaultOrder);
  const options = orderOptions.filter(
    ({ value }) => orders?.includes(value) ?? true,
  );
  const order = options.some(({ value }) => value === localOrder)
    ? localOrder
    : (options[0]?.value ?? "most-change");
  const orderMenu =
    options.length > 1
      ? (menu?.order ?? {
          value: order,
          options,
          onChange: (value: string) => {
            const selected = options.find((option) => option.value === value);
            if (selected) setOrder(selected.value);
          },
        })
      : undefined;
  const current =
    firstVisit && (space ? firstVisit.space.id === space.id : !scopeIds?.length)
      ? firstVisit
      : undefined;
  const spaceChanges = space && changes.find(({ id }) => id === space.id);
  const goalRows = spaceChanges?.goals?.filter(hasChanges) ?? [];
  const chartSize =
    space && (size === "S" || size === "phone" || goalRows.length === 0)
      ? "S"
      : size;
  const positive = space
    ? chartSize === "S" && spaceChanges
      ? [spaceChanges].filter(hasChanges)
      : goalRows
    : changes.filter(
        (change) =>
          (!scopeIds?.length || scopeIds.includes(change.id)) &&
          hasChanges(change),
      );
  const hasContent = current ? current.goals.length > 0 : positive.length > 0;
  const showEmpty = !hasContent && (!state || state.kind === "ready");
  const frameState =
    showEmpty || state?.kind === "empty"
      ? {
          kind: "empty" as const,
          message: nothingNewText(t),
          ...(state?.kind === "empty" ? state : undefined),
        }
      : state?.kind === "loading"
        ? { shape: "bars" as const, ...state }
        : state;
  const showCurrentGoals = current && hasContent;
  const currentTitle =
    showCurrentGoals &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const pending = state?.kind === "loading" || state?.kind === "failed";
  const body =
    hasContent &&
    (showCurrentGoals ? (
      <CurrentGoals
        goals={current.goals}
        viewer={current.viewer}
        viewerId={current.viewerId}
        size={size}
      />
    ) : (
      <ChangeBody
        changes={positive}
        size={chartSize}
        space={space}
        byKind={(orderMenu?.value ?? order) === "by-kind"}
      />
    ));

  return (
    <WidgetFrame
      {...frameProps}
      title={
        currentTitle
          ? t("ui.spaceOverview.sinceYouLooked.currentGoalsTitle", {
              space: `\u2068${current.space.name}\u2069`,
            })
          : t("ui.spaceOverview.sinceYouLooked.title")
      }
      icon={History}
      size={size}
      state={frameState}
      className={cx(styles.frame, className)}
      cardClassName={cx(pending && styles.pending, cardClassName)}
      menu={menu || orderMenu ? { ...menu, order: orderMenu } : undefined}
      seeAll={
        seeAll && {
          ...seeAll,
          label: showCurrentGoals
            ? t("ui.spaceOverview.sinceYouLooked.seeAllGoals")
            : t("ui.spaceOverview.sinceYouLooked.seeAllFeed"),
        }
      }
    >
      {body || null}
    </WidgetFrame>
  );
}
