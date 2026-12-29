import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  CircleAlert,
  Info,
  CircleCheck,
  TriangleAlert,
  CircleX,
  Clock,
  type LucideIcon,
} from "lucide-react";
import { Icon } from "../../icon";
import { partClassName } from "../../styles/part-class-name";
import { Link } from "../link";
import styles from "./notice.module.css";
export type NoticeProps = PartProps<"div"> & {
  tone?: "info" | "success" | "warning" | "danger" | "stale";
  variant?: "inline" | "boxed" | "tinted";
  title?: string;
  action?: { label: string; onClick: () => void };
  /** Replaces the tone's icon. */
  icon?: LucideIcon;
};
const icons = {
  info: Info,
  success: CircleCheck,
  warning: TriangleAlert,
  danger: CircleX,
  stale: Clock,
};
export function Notice({
  tone = "info",
  variant = "inline",
  title,
  action,
  icon: ownIcon,
  children,
  render,
  className,
  ...props
}: NoticeProps) {
  const tinted = variant === "tinted";
  const icon =
    ownIcon ?? (tinted && tone === "danger" ? CircleAlert : icons[tone]);
  const own = {
    className: partClassName(styles.notice, className),
    "data-variant": variant,
    "data-tone": tone,
    children: (state: object) => {
      const content =
        typeof children === "function" ? children(state) : children;
      const message = (
        <>
          <bdi>{content}</bdi>
          {action && (
            <>
              <span className={styles.gap}> </span>
              <Link
                className={styles.action}
                render={<button type="button" />}
                onClick={action.onClick}
              >
                {action.label}
              </Link>
            </>
          )}
        </>
      );
      return (
        <>
          <Icon
            icon={icon}
            size={tinted ? "md" : undefined}
            className={styles.icon}
          />
          <div className={styles.content}>
            {title ? (
              <p className={styles.title} dir="auto">
                {title}
              </p>
            ) : null}
            {tinted ? <div>{message}</div> : message}
          </div>
        </>
      );
    },
  };
  return renderElement("div", mergeProps(own, props), render);
}
