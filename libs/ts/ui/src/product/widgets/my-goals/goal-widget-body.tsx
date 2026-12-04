import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { DotStrip, type DotStripAppearance } from "../../../patterns/dot-strip";
import type { WidgetFrameSize } from "../../../patterns/widget-frame";
import { CheckPipsLegend } from "../../goals/check-pips";
import { GoalStatus } from "../../goals/goal-status";
import { StatusLabel } from "../../shared/status-label";
import type { GoalWidgetGoal, GoalWidgetProps } from "./my-goals";
import styles from "./my-goals.module.css";

const historyStates = {
  on: { label: "On track", appearance: "positive" },
  risk: { label: "At risk", appearance: "caution" },
  off: { label: "Off track", appearance: "negative" },
  none: { label: "Not set yet", appearance: "empty" },
} satisfies Record<string, { label: string; appearance: DotStripAppearance }>;

function GoalMarker({
  goal,
  marker,
}: {
  goal: GoalWidgetGoal;
  marker: GoalWidgetProps["marker"];
}) {
  if (marker === "owner" && goal.owner) {
    const { name, initial, imageUrl } = goal.owner;
    const label = name.trim().split(/\s+/u)[0] || name;
    return (
      <span className={styles.marker} title={name}>
        <Avatar size="xs" aria-hidden="true">
          {imageUrl && <AvatarImage src={imageUrl} alt="" />}
          <AvatarFallback>{initial}</AvatarFallback>
        </Avatar>
        <span>{label}</span>
      </span>
    );
  }
  if (marker !== "agent" || !goal.agent) return null;
  const { name, initial, tone } = goal.agent;
  return (
    <span className={styles.marker}>
      <Tile size="xs" letter={initial} tone={tone} />
      <span>{name}</span>
    </span>
  );
}

function GoalHistory({ goal }: { goal: GoalWidgetGoal }) {
  const history = goal.history?.slice(-8) ?? [];
  const latest = history.at(-1);
  return (
    <DotStrip
      className={styles.history}
      name={`${goal.name}, health by week`}
      cells={history.map(({ id, label, health }) => ({
        id,
        label,
        current: id === latest?.id,
        status: historyStates[health ?? "none"].label,
        appearance: historyStates[health ?? "none"].appearance,
      }))}
      words={
        latest
          ? `This week: ${historyStates[latest.health ?? "none"].label}`
          : "No health history yet"
      }
    />
  );
}

export function GoalWidgetBody({
  goals,
  size,
  marker,
  showSpace,
}: {
  goals: readonly GoalWidgetGoal[];
  size: WidgetFrameSize;
  marker: GoalWidgetProps["marker"];
  showSpace: boolean;
}) {
  const expanded = size === "M" || size === "L";
  const showHistory = size === "L";
  const hasHistory =
    showHistory && goals.some(({ history }) => history?.length);
  return (
    <>
      <div className={styles.goalList} data-size={size}>
        {hasHistory && (
          <div className={styles.ends} aria-hidden="true">
            <span>8 weeks ago</span>
            <span>This week</span>
          </div>
        )}
        <ul className={styles.rows} role="list">
          {goals.map((goal) => {
            const recipient = expanded ? goal.waitingOnViewer?.name : undefined;
            const showMarker =
              expanded && (marker === "owner" ? goal.owner : goal.agent);
            return (
              <li className={styles.item} key={goal.id}>
                <div className={styles.details}>
                  <GoalStatus
                    goal={{
                      name: goal.name,
                      space:
                        expanded && showSpace ? goal.space?.name : undefined,
                      due: goal.deadline.label,
                      state: goal.health,
                      checks: goal.checks,
                      reason: goal.reason,
                    }}
                  />
                  {(showMarker || recipient) && (
                    <div className={styles.meta}>
                      {showMarker && <GoalMarker goal={goal} marker={marker} />}
                      {recipient && (
                        <StatusLabel
                          className={styles.waiting}
                          object="request"
                          state="waiting"
                          who={recipient}
                          viewer={recipient}
                        />
                      )}
                    </div>
                  )}
                </div>
                {showHistory && <GoalHistory goal={goal} />}
              </li>
            );
          })}
        </ul>
      </div>
      <div className={styles.legend}>
        <CheckPipsLegend aria-label="Check states" />
        {showHistory && (
          <ul
            className={styles.historyLegend}
            role="list"
            aria-label="Health states"
          >
            {Object.entries(historyStates).map(([state, { label }]) => (
              <li key={state}>
                <span
                  className={styles.swatch}
                  data-state={state}
                  aria-hidden="true"
                />
                {label}
              </li>
            ))}
          </ul>
        )}
      </div>
    </>
  );
}
