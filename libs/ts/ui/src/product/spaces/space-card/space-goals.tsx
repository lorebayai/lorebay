"use client";

import { useState, type KeyboardEvent } from "react";
import { Tooltip, TooltipContent } from "../../../primitives/tooltip";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import styles from "./space-card.module.css";

type GoalState = "off" | "risk" | "on";

export interface SpaceGoal {
  id: string;
  name: string;
  state: GoalState;
}

const words = {
  off: "off track",
  risk: "at risk",
  on: "on track",
} satisfies Record<GoalState, string>;

const order = ["off", "risk", "on"] as const;
const countFormat = new Intl.NumberFormat("en-US");

export function countLabel(
  count: number,
  singular: string,
  plural = `${singular}s`,
) {
  return `${countFormat.format(count)} ${count === 1 ? singular : plural}`;
}

export function SpaceGoals({
  goals,
  fallback,
}: {
  goals: readonly SpaceGoal[];
  fallback?: string;
}) {
  const [hovered, setHovered] = useState<HTMLElement | null>(null);
  const [index, setIndex] = useState<number | null>(null);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const sorted = order.flatMap((state) =>
    goals.filter((goal) => goal.state === state),
  );
  if (sorted.length === 0)
    return fallback ? <span className={styles.meta}>{fallback}</span> : null;

  const summary = [
    countLabel(goals.length, "goal"),
    ...order.flatMap((state) => {
      const count = goals.filter((goal) => goal.state === state).length;
      return count ? [`${countFormat.format(count)} ${words[state]}`] : [];
    }),
  ].join(" · ");
  const target = index === null ? hovered : anchor;
  const active = sorted[index ?? Number(hovered?.dataset.index)];
  const activeLabel = active ? `${active.name}, ${words[active.state]}` : "";

  function select(strip: HTMLElement, next: number) {
    const segment = strip.children.item(next);
    if (segment instanceof HTMLElement) {
      setIndex(next);
      setAnchor(segment);
    }
  }

  function clear() {
    setHovered(null);
    setIndex(null);
    setAnchor(null);
  }

  function handleKey(event: KeyboardEvent<HTMLSpanElement>) {
    const current = index ?? 0;
    const positions: Partial<Record<string, number>> = {
      Home: 0,
      End: sorted.length - 1,
      ArrowLeft: Math.max(0, current - 1),
      ArrowRight: Math.min(sorted.length - 1, current + 1),
    };
    const next = positions[event.key];
    if (next !== undefined) {
      event.preventDefault();
      select(event.currentTarget, next);
    }
    if (event.key === "Escape" && target) {
      event.preventDefault();
      clear();
    }
  }

  return (
    <span className={styles.goals}>
      <span
        className={styles.strip}
        role="img"
        tabIndex={0}
        aria-label={`${summary}: ${sorted.map((goal) => `${goal.name}, ${words[goal.state]}`).join("; ")}`}
        onFocus={(event) => {
          select(event.currentTarget, 0);
        }}
        onBlur={clear}
        onKeyDown={handleKey}
        onPointerLeave={() => {
          setHovered(null);
        }}
      >
        {sorted.map((goal, goalIndex) => (
          <span
            key={goal.id}
            className={styles.segment}
            data-index={goalIndex}
            data-state={goal.state}
            data-active={active?.id === goal.id ? "" : undefined}
            onPointerEnter={(event) => {
              if (event.pointerType !== "touch")
                setHovered(event.currentTarget);
            }}
          />
        ))}
      </span>
      <span aria-hidden="true" className={styles.meta}>
        {summary}
      </span>
      <VisuallyHidden role="status">
        {index !== null && index > 0 ? activeLabel : ""}
      </VisuallyHidden>
      <Tooltip open={Boolean(active && target)}>
        <TooltipContent
          anchor={target}
          align="center"
          sideOffset={5}
          aria-hidden="true"
          data-instant={index !== null ? "" : undefined}
          className={styles.goalTip}
        >
          {active && (
            <>
              <strong>{active.name}</strong>
              <span>{words[active.state]}</span>
            </>
          )}
        </TooltipContent>
      </Tooltip>
    </span>
  );
}
