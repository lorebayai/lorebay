"use client";

import { ChevronRight } from "lucide-react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { HealthFigure } from "../../spaces/space-card";
import {
  GoalWidget,
  type GoalWidgetGoal,
  type GoalWidgetProps,
  type MyGoalsProps,
} from "../my-goals";
import styles from "./goals.module.css";

export type SpaceGoal = GoalWidgetGoal & {
  owner: NonNullable<GoalWidgetGoal["owner"]>;
};

export type GoalsProps = Omit<
  GoalWidgetProps,
  | "goals"
  | "title"
  | "marker"
  | "showSpace"
  | "phoneRows"
  | "seeAll"
  | "healthFigure"
> & {
  goals: readonly SpaceGoal[];
  /** Supply the space ID when the input includes goals from multiple spaces. */
  spaceId?: string;
  seeAll?: MyGoalsProps["seeAll"];
  /** Supply a creation action when the viewer can create a goal. */
  onNewGoal?: () => void;
};

const healths = {
  off: "off-track",
  risk: "at-risk",
  on: "on-track",
} as const;

export function Goals({
  goals,
  spaceId,
  scope,
  state,
  seeAll,
  onNewGoal,
  ...props
}: GoalsProps) {
  const spaceGoals =
    spaceId === undefined
      ? goals
      : goals.filter(({ space }) => space?.id === spaceId);
  const hasGoals = scope?.length
    ? spaceGoals.some(({ space }) => scope.some(({ id }) => id === space?.id))
    : spaceGoals.length > 0;

  const emptyState =
    state?.kind === "empty"
      ? state
      : !hasGoals && (!state || state.kind === "ready")
        ? { kind: "empty" as const }
        : undefined;
  const emptyMessage = emptyState?.message ?? "No goals";

  return (
    <GoalWidget
      {...props}
      title="Goals"
      goals={spaceGoals}
      scope={scope}
      marker="owner"
      showSpace={false}
      phoneRows={1}
      healthFigure={(inScope) => (
        <HealthFigure
          mode="bar"
          goals={inScope.map(({ health }) => healths[health])}
        />
      )}
      seeAll={seeAll && { ...seeAll, label: "See all goals" }}
      state={
        emptyState
          ? {
              illustration: false,
              ...emptyState,
              message: onNewGoal ? (
                <>
                  {emptyMessage}
                  <span className={styles.create}>
                    <span aria-hidden="true">·</span>
                    <Button
                      variant="ghost"
                      size="sm"
                      className={styles.newGoal}
                      onClick={onNewGoal}
                    >
                      New goal
                      <Icon icon={ChevronRight} className={styles.chevron} />
                    </Button>
                  </span>
                </>
              ) : (
                emptyMessage
              ),
            }
          : state
      }
    />
  );
}
