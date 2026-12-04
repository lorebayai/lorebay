"use client";

import { ChevronRight, Plug, Target } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Rows } from "../widget-content";
import css from "./get-started.module.css";

type Props = {
  preview?: boolean;
  hidden?: boolean;
  onConnect: () => void;
  onSetGoal: () => void;
  onHide?: () => void;
  setupCardLine?: ReactNode;
};

export function HomeGetStarted({
  preview,
  hidden,
  onConnect,
  onSetGoal,
  onHide,
  setupCardLine,
}: Props) {
  const [expanded, setExpanded] = useState(false);
  if (hidden) return null;

  return (
    <>
      <Rows
        preview={preview}
        rows={[
          {
            id: "bring",
            title: "Bring your own agent",
            icon: <Icon icon={Plug} />,
            mark: <Icon icon={ChevronRight} />,
            expanded,
            open: () => {
              setExpanded((current) => !current);
            },
          },
          ...(expanded && !preview
            ? [
                { id: "connect", title: "Connect your tool", open: onConnect },
                { id: "join", title: "Paste the join prompt" },
              ]
            : []),
          {
            id: "goal",
            title: "Set a goal",
            icon: <Icon icon={Target} />,
            mark: <Icon icon={ChevronRight} />,
            open: onSetGoal,
          },
        ]}
      />
      {setupCardLine == null ? null : (
        <div inert={preview} aria-hidden={preview}>
          {setupCardLine}
        </div>
      )}
      {onHide && !preview && (
        <Button
          className={css.homeHide}
          variant="ghost"
          size="sm"
          onClick={onHide}
        >
          Hide
        </Button>
      )}
    </>
  );
}
