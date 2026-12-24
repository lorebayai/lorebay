"use client";

import { useTranslations } from "#translator";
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
import styles from "./since-you-looked.module.css";

const kinds = [
  { id: "goal", one: "goal update", many: "goal updates" },
  { id: "result", one: "result", many: "results" },
  { id: "answer", one: "answer", many: "answers" },
  { id: "knowledge", one: "Knowledge change", many: "Knowledge changes" },
  {
    id: "people-and-live-views",
    one: "people and live views",
    many: "people and live views",
  },
] as const;
const orderOptions = [
  { value: "most-change", label: "Most change" },
  { value: "by-kind", label: "By kind" },
] as const;
const limits = { S: 3, M: 5, L: 8, phone: 3 };
const healthRank = { off: 0, risk: 1, on: 2 } as const;
const number = new Intl.NumberFormat("en-US");

export type SinceYouLookedKind = (typeof kinds)[number]["id"];
export type SinceYouLookedOrder = (typeof orderOptions)[number]["value"];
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

function countLabel(value: number, one: string, many = `${one}s`) {
  return `${number.format(value)} ${value === 1 ? one : many}`;
}

function hasChanges({ counts }: SinceYouLookedChange) {
  return Object.values(counts).some((value) => value > 0);
}

function kindParts(counts: SinceYouLookedCounts) {
  return kinds.map(({ id, one, many }) => {
    const value = counts[id] ?? 0;
    return { id, value, label: value === 1 ? one : many };
  });
}

function updateDetail(
  update: SinceYouLookedUpdate,
): NonNullable<BarListRow["detail"]> {
  if ("noUpdateSince" in update) {
    const text = `No goal update since ${update.noUpdateSince}`;
    return { content: <span className={styles.update}>{text}</span>, text };
  }
  const quote = `“${update.text}”`;
  return {
    text: `${update.author.name}: ${quote} ${update.age}`,
    content: (
      <span className={styles.update}>
        <Tile
          letter={
            update.author.letter ?? Array.from(update.author.name)[0] ?? ""
          }
          tone={update.author.tone}
          size="sm"
          className={styles.updateMark}
        />
        <VisuallyHidden>{update.author.name}: </VisuallyHidden>
        <span className={styles.quote}>{quote}</span>
        <small>{update.age}</small>
      </span>
    ),
  };
}

function changeRows(
  changes: readonly SinceYouLookedChange[],
  byKind: boolean,
  showUpdates: boolean,
  limit: number,
): BarListRow[] {
  const rows = byKind
    ? kinds.map(({ id, many }) => ({
        id,
        label: many.charAt(0).toUpperCase() + many.slice(1),
        segments: changes.map((row) => ({
          id: row.id,
          label: row.name,
          value: row.counts[id] ?? 0,
        })),
      }))
    : changes.map(({ id, name, counts, update }) => ({
        id,
        label: name,
        segments: kindParts(counts),
        detail: showUpdates && update ? updateDetail(update) : undefined,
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
    Object.fromEntries(
      kinds.map(({ id }) => [
        id,
        changes.reduce((sum, row) => sum + (row.counts[id] ?? 0), 0),
      ]),
    ),
  );
  const total = parts.reduce((sum, { value }) => sum + value, 0);
  const summary = (
    <p className={styles.lead} dir="auto">
      {countLabel(total, "change")}{" "}
      <span>in {space?.name ?? countLabel(changes.length, "space")}.</span>
    </p>
  );
  if (size === "S" || size === "phone") {
    return (
      <div className={styles.changes}>
        {summary}
        <div className={styles.compact}>
          <StackedBar
            name="Since you looked, by kind"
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
                .map(({ id, value, label }) => (
                  <span key={id}>
                    <b>{number.format(value)}</b>&nbsp;{label}
                  </span>
                ))}
            </p>
          </div>
        </div>
      </div>
    );
  }

  const withUpdates = size === "L" && !byKind;
  const rows = changeRows(changes, byKind, withUpdates, limits[size]);
  const subject = byKind ? "Kind" : space ? "Goal" : "Space";
  const grouping = subject.toLowerCase();
  const table = barListTable(t, rows, {
    caption: `Changes by ${grouping}`,
    rowColumn: subject,
    valueColumn: "Changes",
  });

  return (
    <div className={styles.changes}>
      {summary}
      <Figure
        className={styles.chart}
        name={`Since you looked, by ${grouping}. Most in ${rows[0]?.label ?? ""}`}
        table={
          byKind
            ? table
            : {
                ...table,
                columns: table.columns.map((column) => ({
                  ...column,
                  label:
                    kinds.find(({ id }) => column.id === `segment:${id}`)
                      ?.many ?? column.label,
                })),
              }
        }
      >
        <BarList
          name={`Changes by ${grouping}`}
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
                <span>{status.reason ?? `due ${status.due}`}</span>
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
        aria-label="Check states"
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
  const [localOrder, setOrder] = useState<SinceYouLookedOrder>(defaultOrder);
  const options = orderOptions.filter(
    ({ value }) => orders?.includes(value) ?? true,
  );
  const order = options.some(({ value }) => value === localOrder)
    ? localOrder
    : (options[0]?.value ?? "most-change");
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
          message: "Nothing new since you looked",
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
        byKind={(menu?.order?.value ?? order) === "by-kind"}
      />
    ));

  return (
    <WidgetFrame
      {...frameProps}
      title={
        currentTitle
          ? `Current goals in ${current.space.name}`
          : "Since you looked"
      }
      icon={History}
      size={size}
      state={frameState}
      className={cx(styles.frame, className)}
      cardClassName={cx(pending && styles.pending, cardClassName)}
      menu={{
        ...menu,
        order:
          menu?.order ??
          (options.length > 1
            ? {
                value: order,
                options,
                onChange: (value) => {
                  const selected = options.find(
                    (option) => option.value === value,
                  );
                  if (selected) setOrder(selected.value);
                },
              }
            : undefined),
      }}
      seeAll={
        seeAll && {
          ...seeAll,
          label: showCurrentGoals
            ? "See all goals, worst first"
            : "See all in Feed",
        }
      }
    >
      {body || null}
    </WidgetFrame>
  );
}
