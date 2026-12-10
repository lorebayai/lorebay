"use client";

import { CircleDashed, Target } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { CountStrip } from "../../../patterns/count-strip";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import type { GoalStatusChecks } from "../../goals/goal-status";
import { GoalWidgetBody } from "./goal-widget-body";
import styles from "./my-goals.module.css";

export type GoalWidgetHealth = "off" | "risk" | "on";
export type GoalWidgetOrder = "health" | "deadline";

export interface GoalWidgetGoal {
  id: string;
  name: string;
  health: GoalWidgetHealth;
  checks: GoalStatusChecks;
  /** A sortable ISO calendar date and its localized display label. */
  deadline: { date: string; label: string };
  space?: { id: string; name: string };
  owner?: { id: string; name: string; initial: string; imageUrl?: string };
  agent?: {
    name: string;
    initial: string;
    tone?: "tint-1" | "tint-2" | "tint-3";
  };
  waitingOnViewer?: { name: string };
  reason?: string;
  /** Up to eight entries, from oldest through the current week. */
  history?: readonly {
    id: string;
    label: string;
    health: GoalWidgetHealth | null;
  }[];
}

export type GoalWidgetProps = Omit<
  WidgetFrameProps,
  "icon" | "children" | "footer" | "loadingPlaceholder"
> & {
  goals: readonly GoalWidgetGoal[];
  marker?: "agent" | "owner";
  showSpace?: boolean;
  phoneRows?: number;
  defaultOrder?: GoalWidgetOrder;
  /** Replaces the ring and the health counts; receives the goals in scope. */
  healthFigure?: (goals: readonly GoalWidgetGoal[]) => ReactNode;
};

type SeeAllTarget =
  { href: string; onClick?: never } | { onClick: () => void; href?: never };

export type MyGoalsProps = Omit<
  GoalWidgetProps,
  "title" | "marker" | "showSpace" | "phoneRows" | "seeAll" | "healthFigure"
> & {
  /** Supply the viewer's ID when the input includes other owners' goals. */
  ownerId?: string;
  seeAll?: SeeAllTarget;
};

const orders = [
  { value: "health", label: "Worst health first" },
  { value: "deadline", label: "Nearest deadline" },
] as const;

const healthItems = [
  { id: "off", label: "Off track", tone: "danger" },
  { id: "risk", label: "At risk", tone: "warning" },
  { id: "on", label: "On track", tone: "success" },
] as const;
const healthRank = { off: 0, risk: 1, on: 2 };
const limits = { S: 3, M: 5, L: 8 };

const countWords = [
  "Zero",
  "One",
  "Two",
  "Three",
  "Four",
  "Five",
  "Six",
  "Seven",
  "Eight",
  "Nine",
  "Ten",
];
const healthSentence = (count: number, label: string) =>
  `${countWords[count] ?? String(count)} ${count === 1 ? "is" : "are"} ${label}.`;

function scopedGoals(
  goals: readonly GoalWidgetGoal[],
  scope: WidgetFrameProps["scope"],
) {
  if (!scope?.length) return goals;
  const ids = new Set(scope.map(({ id }) => id));
  return goals.filter(({ space }) => space && ids.has(space.id));
}

export function GoalHealthCounts({
  counts,
}: {
  counts: Record<GoalWidgetHealth, number>;
}) {
  return (
    <CountStrip
      name="Goals by health"
      by="state"
      items={healthItems.map(({ id, label, tone }) => ({
        id,
        label: label.toLowerCase(),
        tone,
        count: counts[id],
        loud: id === "off" && counts.off > 0,
      }))}
    />
  );
}

function GoalRing({
  on,
  off,
  risk,
  total,
}: {
  on: number;
  off: number;
  risk: number;
  total: number;
}) {
  return (
    <div className={styles.ringLine}>
      <svg className={styles.ring} viewBox="0 0 64 64" aria-hidden="true">
        <circle className={styles.track} cx="32" cy="32" r="28" />
        {on > 0 && (
          <circle
            className={styles.arc}
            cx="32"
            cy="32"
            r="28"
            pathLength="100"
            strokeDasharray={`${String((on / total) * 100)} 100`}
            transform="rotate(-90 32 32)"
          />
        )}
      </svg>
      <p className={styles.summary}>
        <strong>
          {on} of {total} on track.
        </strong>{" "}
        {off
          ? healthSentence(off, "off track")
          : risk
            ? healthSentence(risk, "at risk")
            : "All on track."}
      </p>
    </div>
  );
}

export function GoalWidget({
  goals,
  size = "M",
  title,
  state,
  marker = "agent",
  showSpace = true,
  phoneRows = 3,
  defaultOrder = "health",
  healthFigure,
  scope,
  menu,
  ...props
}: GoalWidgetProps) {
  const [order, setOrder] = useState<GoalWidgetOrder>(defaultOrder);
  const [announcement, setAnnouncement] = useState("");
  const selectedOrder = menu?.order?.value ?? order;
  const orderOptions = menu?.order?.options ?? orders;
  const scoped = scopedGoals(goals, scope);
  const compact = size === "S" || size === "phone";
  const total = scoped.length;
  const counts = { off: 0, risk: 0, on: 0 };
  for (const goal of scoped) counts[goal.health]++;
  const rows = [...scoped]
    .sort(
      (a, b) =>
        (selectedOrder === "deadline"
          ? 0
          : healthRank[a.health] - healthRank[b.health]) ||
        a.deadline.date.localeCompare(b.deadline.date, "en-US"),
    )
    .slice(0, size === "phone" ? phoneRows : limits[size]);
  const displayState =
    total === 0 && (!state || state.kind === "ready")
      ? {
          kind: "empty" as const,
          illustration: false as const,
          message: "No goals",
        }
      : state;
  const body = total > 0 && (
    <div className={styles.body}>
      {healthFigure ? (
        healthFigure(scoped)
      ) : compact ? (
        <GoalHealthCounts counts={counts} />
      ) : (
        <GoalRing {...counts} total={total} />
      )}
      <GoalWidgetBody
        goals={rows}
        size={size}
        marker={marker}
        showSpace={showSpace}
      />
    </div>
  );

  const frame = (
    <WidgetFrame
      {...props}
      title={title}
      icon={Target}
      size={size}
      scope={scope?.map((entry) => ({
        ...entry,
        onClear: (id) => {
          entry.onClear(id);
          const remaining = scope.filter((item) => item.id !== id);
          setAnnouncement(
            `${title} shows ${remaining.length ? remaining.map(({ label }) => label).join(", ") : "every space"}`,
          );
        },
      }))}
      menu={{
        ...menu,
        order: {
          value: selectedOrder,
          options: orderOptions,
          onChange: (value) => {
            if (menu?.order) menu.order.onChange(value);
            else {
              const choice = orders.find((item) => item.value === value);
              if (choice) setOrder(choice.value);
            }
            const choice = orderOptions.find((item) => item.value === value);
            if (choice && value !== selectedOrder)
              setAnnouncement(`${title}, ${choice.label.toLowerCase()}`);
          },
        },
      }}
      state={
        displayState?.kind === "loading"
          ? { shape: "rows", ...displayState }
          : displayState
      }
      loadingPlaceholder={
        displayState?.kind === "loading" && body ? body : undefined
      }
    >
      {body || null}
    </WidgetFrame>
  );
  return (
    <>
      {frame}
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </>
  );
}

export function MyGoals({
  goals,
  ownerId,
  seeAll,
  scope,
  state,
  ...props
}: MyGoalsProps) {
  const owned =
    ownerId === undefined
      ? goals
      : goals.filter(({ owner }) => owner?.id === ownerId);
  const count = scopedGoals(owned, scope).length;
  const action: WidgetFrameSeeAll | undefined = seeAll && {
    ...seeAll,
    label: `See all ${String(count)} ${count === 1 ? "goal" : "goals"}`,
  };
  const empty =
    !state || state.kind === "ready" ? count === 0 : state.kind === "empty";
  return (
    <GoalWidget
      {...props}
      title="My goals"
      goals={owned}
      scope={scope}
      state={
        empty
          ? {
              kind: "empty",
              message:
                owned.length > 0 && scope?.length
                  ? "No goals in the selected spaces"
                  : "You own no goals yet",
              illustration: (
                <Icon icon={CircleDashed} className={styles.emptyIcon} />
              ),
              ...(state?.kind === "empty" ? state : undefined),
            }
          : state
      }
      seeAll={action}
    />
  );
}
