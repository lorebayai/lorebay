"use client";

import { Toolbar, ToolbarButton } from "@ui-sdk/react/toolbar";
import { TooltipShortcut } from "@ui-sdk/react/tooltip";
import { Ellipsis, Pin, Search } from "lucide-react";
import { useState } from "react";
import { Kbd } from "../kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import styles from "./icon-button-stories.module.css";
import { IconButton } from "./icon-button";

export function GoalActionsStory() {
  const [pinned, setPinned] = useState(false);
  const pinAction = pinned ? "Unpin from Home" : "Pin to Home";

  return (
    <Toolbar aria-label="Goal actions" className={styles.toolbar} loop>
      <Tooltip shortcut="mod+k">
        <ToolbarButton
          render={
            <TooltipTrigger
              render={<IconButton icon={Search} label="Search" />}
            />
          }
        />
        <TooltipContent align="center" sideOffset={6}>
          Search
          <TooltipShortcut className={styles.shortcut}>
            {({ text }) =>
              text
                .replace(/[\u2066-\u2069]/g, "")
                .split(/\+|(?<=⌘)/)
                .map((key) => (
                  <Kbd key={key} variant="tooltip">
                    {key}
                  </Kbd>
                ))
            }
          </TooltipShortcut>
        </TooltipContent>
      </Tooltip>
      <Tooltip closeOnPress={false}>
        <ToolbarButton
          render={
            <TooltipTrigger
              render={
                <IconButton
                  icon={Pin}
                  label={pinAction}
                  aria-pressed={pinned}
                  onClick={() => {
                    setPinned(!pinned);
                  }}
                />
              }
            />
          }
        />
        <TooltipContent align="center" sideOffset={6}>
          {pinAction}
        </TooltipContent>
      </Tooltip>
      <Tooltip>
        <ToolbarButton
          render={
            <TooltipTrigger
              render={<IconButton icon={Ellipsis} label="More actions" />}
            />
          }
        />
        <TooltipContent align="center" sideOffset={6}>
          More actions
        </TooltipContent>
      </Tooltip>
    </Toolbar>
  );
}
