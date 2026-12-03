"use client";

import { Bell, Ellipsis } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import {
  IconButton,
  type IconButtonProps,
} from "../../../primitives/icon-button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
  type PopoverProps,
} from "../../../primitives/popover";
import { cx } from "../../../styles/cx";
import styles from "./notification-bell.module.css";

type NotificationIconButtonProps = Omit<IconButtonProps, "icon"> & {
  glyph: "bell" | "ellipsis";
};

export function NotificationIconButton({
  glyph,
  children,
  ...props
}: NotificationIconButtonProps) {
  const icon = glyph === "bell" ? Bell : Ellipsis;
  return (
    <IconButton {...props} icon={icon}>
      {children === undefined ? (
        <Icon icon={icon} size={glyph === "bell" ? "md" : "sm"} />
      ) : (
        children
      )}
    </IconButton>
  );
}

export type NotificationBellProps = Omit<PopoverProps, "children"> & {
  className?: string;
  /** Include the unseen count in the trigger's accessible name. */
  label: string;
  unseenCount: number;
  children: ReactNode;
};

export function NotificationBell({
  className,
  label,
  unseenCount,
  children,
  ...props
}: NotificationBellProps) {
  const capped = unseenCount > 99;

  return (
    <Popover {...props}>
      <span className={styles.triggerWrap} data-notification-bell>
        <PopoverTrigger
          className={cx(styles.trigger, className)}
          render={<NotificationIconButton glyph="bell" label={label} />}
        />
        {unseenCount > 0 && (
          <Badge
            className={styles.badge}
            variant="new"
            aria-hidden="true"
            data-capped={capped || undefined}
          >
            {capped ? "99+" : unseenCount}
          </Badge>
        )}
      </span>
      <PopoverContent className={styles.content} align="end">
        {children}
      </PopoverContent>
    </Popover>
  );
}
