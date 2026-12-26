"use client";

import { useTranslations } from "#translator";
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
  const t = useTranslations();
  const [expanded, setExpanded] = useState(false);
  if (hidden) return null;

  return (
    <>
      <Rows
        preview={preview}
        rows={[
          {
            id: "bring",
            title: t("ui.homeWidgets.getStarted.bringYourOwnAgent"),
            icon: <Icon icon={Plug} />,
            mark: <Icon icon={ChevronRight} />,
            expanded,
            open: () => {
              setExpanded((current) => !current);
            },
          },
          ...(expanded && !preview
            ? [
                {
                  id: "connect",
                  title: t("ui.homeWidgets.getStarted.connectYourTool"),
                  open: onConnect,
                },
                {
                  id: "join",
                  title: t("ui.homeWidgets.getStarted.pasteJoinPrompt"),
                },
              ]
            : []),
          {
            id: "goal",
            title: t("ui.homeWidgets.getStarted.setAGoal"),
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
          {t("ui.homeWidgets.getStarted.hide")}
        </Button>
      )}
    </>
  );
}
