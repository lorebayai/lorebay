"use client";

import { useTranslations } from "#translator";
import { ChevronRight, Ellipsis, Plug, Target } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { setupWords } from "../../spaces/setup-card";
import { Rows } from "../widget-content";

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
  const words = setupWords(useTranslations());
  const [expanded, setExpanded] = useState(false);
  if (hidden) return null;

  return (
    <>
      <Rows
        preview={preview}
        rows={[
          {
            id: "bring",
            title: words.bringYourOwn,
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
                  title: words.connectTool,
                  open: onConnect,
                },
                {
                  id: "join",
                  title: words.pastePrompt,
                },
              ]
            : []),
          {
            id: "goal",
            title: words.setGoal,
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
        <Menu>
          <MenuTrigger
            render={<IconButton icon={Ellipsis} label={words.menu} />}
          />
          <MenuContent aria-label={words.menu}>
            <MenuItem onSelect={onHide}>{words.hide}</MenuItem>
          </MenuContent>
        </Menu>
      )}
    </>
  );
}
