import { createTypeahead, isTypeaheadKey, labelOf } from "@ui-sdk/core";
import {
  Toolbar,
  ToolbarButton,
  ToolbarSeparator,
} from "@ui-sdk/react/toolbar";
import { ChevronRight, Ellipsis, Inbox, Info, Pin, Search } from "lucide-react";
import { useId, useState } from "react";
import { Icon } from "../../icon";
import { Avatar, AvatarFallback } from "../avatar";
import { Card } from "../card";
import { IconButton } from "../icon-button";
import { Kbd } from "../kbd";
import { VisuallyHidden } from "../visually-hidden";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
  type TooltipProps,
} from "./tooltip";
import styles from "./tooltip-stories.module.css";

const longName = "Maximiliana Oyelaran-Featherstonehaugh";
const below = {
  align: "center",
  side: "bottom",
  sideOffset: 6,
  collisionPadding: 38,
} as const;

function GoalActions({
  defaultTip,
  tooltipProps,
}: {
  defaultTip?: "search" | "inbox";
  tooltipProps?: TooltipProps;
}) {
  const [pinned, setPinned] = useState(false);
  const [typeahead] = useState(() => createTypeahead());
  const inboxKeys = useId();
  const pinLabel = pinned ? "Unpin from Home" : "Pin to Home";

  return (
    <Toolbar
      aria-label="Goal actions"
      className={styles.tools}
      onKeyDown={(event) => {
        if (
          event.defaultPrevented ||
          !isTypeaheadKey(event.nativeEvent) ||
          (event.key === " " && !typeahead.active())
        ) {
          return;
        }
        event.preventDefault();
        const buttons = Array.from(
          event.currentTarget.querySelectorAll("button"),
        );
        const match = typeahead(
          event.key,
          buttons.map(labelOf),
          buttons.findIndex((button) => button === event.target),
        );
        buttons[match]?.focus();
      }}
    >
      <Tooltip
        defaultOpen={defaultTip === "search"}
        {...tooltipProps}
        type="label"
      >
        <TooltipTrigger
          aria-keyshortcuts="Meta+K Control+K"
          render={
            <ToolbarButton
              render={<IconButton icon={Search} label="Search" />}
            />
          }
        />
        <TooltipContent {...below}>
          Search
          <span aria-hidden="true" className={styles.keys}>
            <Kbd variant="tooltip">⌘</Kbd>
            <Kbd variant="tooltip">K</Kbd>
          </span>
        </TooltipContent>
      </Tooltip>
      <Tooltip
        defaultOpen={defaultTip === "inbox"}
        {...tooltipProps}
        type="label"
      >
        <TooltipTrigger
          aria-describedby={inboxKeys}
          render={
            <ToolbarButton render={<IconButton icon={Inbox} label="Inbox" />} />
          }
        />
        <TooltipContent {...below}>
          Inbox
          <span aria-hidden="true" className={styles.sequence}>
            <Kbd variant="tooltip">G</Kbd>
            <span>then</span>
            <Kbd variant="tooltip">I</Kbd>
          </span>
        </TooltipContent>
      </Tooltip>
      <VisuallyHidden id={inboxKeys}>Shortcut: G then I</VisuallyHidden>
      <Tooltip {...tooltipProps} type="label">
        <TooltipTrigger
          render={
            <ToolbarButton
              aria-pressed={pinned}
              onClick={() => {
                setPinned(!pinned);
              }}
              render={<IconButton icon={Pin} label={pinLabel} />}
            />
          }
        />
        <TooltipContent {...below}>{pinLabel}</TooltipContent>
      </Tooltip>
      <ToolbarSeparator className={styles.separator} />
      <Tooltip {...tooltipProps} type="label">
        <TooltipTrigger
          render={
            <ToolbarButton
              render={<IconButton icon={Ellipsis} label="More actions" />}
            />
          }
        />
        <TooltipContent {...below}>More actions</TooltipContent>
      </Tooltip>
    </Toolbar>
  );
}

function Member({
  name,
  role,
  defaultOpen,
  tooltipProps,
}: {
  name: string;
  role: string;
  defaultOpen?: boolean;
  tooltipProps?: TooltipProps;
}) {
  const [text, setText] = useState<HTMLSpanElement | null>(null);

  return (
    <div className={styles.member}>
      <Avatar size="sm" aria-hidden="true">
        <AvatarFallback>{name.charAt(0)}</AvatarFallback>
      </Avatar>
      <Tooltip
        defaultOpen={defaultOpen}
        {...tooltipProps}
        type="label"
        onOpenChange={(open, details) => {
          if (open && text && text.scrollWidth <= text.clientWidth) {
            details.cancel();
          }
          tooltipProps?.onOpenChange?.(open, details);
        }}
      >
        <TooltipTrigger className={styles.name}>
          <span ref={setText}>{name}</span>
        </TooltipTrigger>
        <TooltipContent {...below} anchor={text}>
          {name}
        </TooltipContent>
      </Tooltip>
      <span className={styles.role}>{role}</span>
    </div>
  );
}

export function TooltipExample({
  defaultTip,
  showLongName = false,
  space = "Ops & support",
  goal = "Vendor payments",
  member = { name: "Dana Brooks", role: "Finance lead" },
  longMember = { name: longName, role: "Ops & support" },
  tooltipProps,
}: {
  defaultTip?: "search" | "inbox";
  showLongName?: boolean;
  space?: string;
  goal?: string;
  member?: { name: string; role: string };
  longMember?: { name: string; role: string };
  tooltipProps?: TooltipProps;
}) {
  return (
    <div className={styles.stage}>
      <div className={styles.grid}>
        <div className={styles.example}>
          <p className={styles.caption}>
            Icon buttons: hover waits 400ms, the next one opens at once, focus
            opens at once, Escape hides
          </p>
          <div className={styles.bar}>
            <p className={styles.crumb}>
              {space}
              <Icon icon={ChevronRight} className={styles.smallIcon} />
              <strong>{goal}</strong>
            </p>
            <GoalActions defaultTip={defaultTip} tooltipProps={tooltipProps} />
          </div>
        </div>
        <div className={styles.example}>
          <p className={styles.caption}>
            A name cut off at 140px shows in full; a name that fits gets no tip
          </p>
          <Card size="tight" className={styles.members}>
            <div className={styles.headers}>
              <span>Name</span>
              <span>Role</span>
            </div>
            <Member {...member} tooltipProps={tooltipProps} />
            <Member
              {...longMember}
              defaultOpen={showLongName}
              tooltipProps={tooltipProps}
            />
          </Card>
        </div>
      </div>
      <p className={styles.note}>
        <Icon icon={Info} className={styles.smallIcon} />
        Touch never needs a tooltip: every action here also has a visible label
        or an obvious icon.
      </p>
    </div>
  );
}
