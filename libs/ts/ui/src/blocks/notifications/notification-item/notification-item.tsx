import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { LucideIcon } from "lucide-react";
import { cloneElement, type ReactElement, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Link } from "../../../primitives/link";
import { Menu, MenuContent, MenuTrigger } from "../../../primitives/menu";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import { NotificationIconButton } from "../notification-bell/notification-bell";
import styles from "./notification-item.module.css";

export type NotificationItemProps = Omit<PartProps<"li">, "title"> & {
  title: ReactNode;
  body?: ReactNode;
  time: string;
  dateTime: string;
  icon?: LucideIcon;
  link?: ReactElement;
  actionsLabel: string;
  actions?: ReactNode;
} & (
    | { unread?: false; unreadLabel?: undefined }
    | { unread: true; unreadLabel: string }
  );

export function NotificationItem({
  title,
  body,
  time,
  dateTime,
  icon,
  link,
  actionsLabel,
  actions,
  unread,
  unreadLabel,
  className,
  render,
  ...props
}: NotificationItemProps) {
  const own = {
    className: partClassName(styles.item, className),
    "data-variant": unread ? "unread" : "read",
    children: (
      <>
        {icon && (
          <span className={styles.icon}>
            <Icon icon={icon} />
          </span>
        )}
        {unread && <span className={styles.unreadDot} aria-hidden="true" />}
        <div className={styles.copy}>
          <div className={styles.title}>
            {unread && <VisuallyHidden>{unreadLabel}</VisuallyHidden>}
            {link ? (
              <Link
                className={styles.link}
                render={cloneElement(
                  link as ReactElement<Record<string, unknown>>,
                  undefined,
                  <bdi>{title}</bdi>,
                )}
              />
            ) : (
              <bdi>{title}</bdi>
            )}
          </div>
          {body != null && (
            <div className={styles.body} dir="auto">
              {body}
            </div>
          )}
          <time className={styles.time} dateTime={dateTime}>
            {time}
          </time>
        </div>
        {actions != null && (
          <Menu>
            <MenuTrigger
              className={styles.actions}
              render={
                <NotificationIconButton
                  glyph="ellipsis"
                  label={actionsLabel}
                  size="sm"
                />
              }
            />
            <MenuContent align="end" variant="compact">
              {actions}
            </MenuContent>
          </Menu>
        )}
      </>
    ),
  };

  return renderElement("li", mergeProps(own, props), render);
}
