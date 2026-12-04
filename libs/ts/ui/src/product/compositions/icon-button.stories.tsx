import type { Meta, StoryObj } from "@storybook/react-vite";
import { createTooltipController } from "@ui-sdk/react/tooltip";
import { Archive, Target } from "lucide-react";
import { useRef, useState } from "react";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../primitives/tooltip";
import { Tray, TrayHeader } from "../../primitives/tray";
import { CheckPips } from "../goals/check-pips";
import { StatusLabel } from "../shared/status-label";
import { space, world } from "../story-data/world";
import styles from "./icon-button-stories.module.css";

const meta = {
  title: "Product/Compositions/IconButton",
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const goals = ["Vendor payments", "Crew launch"].map((name) => {
  const goal = world.goals.find((entry) => entry.name === name);
  if (!goal) throw new Error("The icon button example requires a sample goal.");
  return goal;
});

function GoalActionsExample() {
  const [reason] = useState(createTooltipController);
  const preview = useRef(true);
  const lockedTrigger = useRef<HTMLButtonElement>(null);

  function endPreview(target: EventTarget) {
    if (
      !preview.current ||
      (target instanceof Node && lockedTrigger.current?.contains(target))
    ) {
      return;
    }
    preview.current = false;
    reason.close();
  }

  return (
    <Tray
      className={styles.tray}
      onPointerEnter={(event) => {
        if (event.pointerType === "mouse") endPreview(event.target);
      }}
      onFocus={(event) => {
        endPreview(event.target);
      }}
    >
      <TrayHeader icon={Target} heading={<h2>Goals</h2>} />
      <Card size="tight" className={styles.sheet}>
        {goals.map((goal) => {
          const unavailable = goal.owner !== world.me.name;
          return (
            <div key={goal.name} className={styles.goal}>
              <p className={styles.name}>
                {goal.name}
                <small>
                  {space(goal.space)?.name} · {goal.owner}
                </small>
              </p>
              <div className={styles.actions}>
                <StatusLabel object="goal" state={goal.state} />
                <Tooltip
                  defaultOpen={unavailable}
                  toggleable={unavailable}
                  controller={unavailable ? reason : undefined}
                  onOpenChange={(open, details) => {
                    if (
                      unavailable &&
                      !open &&
                      details.reason === "trigger-press"
                    )
                      details.cancel();
                  }}
                >
                  <TooltipTrigger
                    ref={unavailable ? lockedTrigger : undefined}
                    render={
                      <IconButton
                        icon={Archive}
                        label={`Archive ${goal.name}`}
                        size="sm"
                        aria-disabled={unavailable || undefined}
                      />
                    }
                  />
                  <TooltipContent align="end" sideOffset={6}>
                    {unavailable
                      ? `Only ${goal.owner.split(" ")[0] ?? goal.owner}, its owner, can archive it.`
                      : "Archive"}
                  </TooltipContent>
                </Tooltip>
              </div>
              <CheckPips
                className={styles.checks}
                name={goal.name}
                checks={goal.checks}
              />
            </div>
          );
        })}
      </Card>
    </Tray>
  );
}

export const GoalActions: Story = {
  render: () => <GoalActionsExample />,
};
