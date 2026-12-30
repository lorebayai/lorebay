import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Seal } from "../../brand/seal";
import { Icon } from "../../icon";
import { InlineOverflow } from "../../styles/inline-overflow";
import { partClassName } from "../../styles/part-class-name";
import styles from "./empty-state.module.css";

type EmptyStateReason = "first-use" | "seal" | "filtered" | "widget";

export type EmptyStateProps = Omit<PartProps<"div">, "title"> & {
  /** The heading, or the widget's single line. Pass null when the surrounding surface supplies a heading. */
  title: ReactNode;
  description: ReactNode;
  action?: ReactNode;
  placement?: "page" | "inline";
  headingLevel?: 1 | 2 | 3;
  reason?: EmptyStateReason;
  /** The first-use preview, including its own accessible label. */
  sample?: ReactNode;
  sealPose?: "empty" | "error" | "approved" | "not-found";
  icon?: LucideIcon;
};

const headingTags = { 1: "h1", 2: "h2", 3: "h3" } as const;

export function EmptyState({
  reason = "first-use",
  placement = "page",
  headingLevel = placement === "page" ? 2 : 3,
  sample,
  sealPose = "empty",
  icon,
  title,
  description,
  action,
  children,
  render,
  className,
  ...props
}: EmptyStateProps) {
  const Heading = headingTags[headingLevel];
  const details = typeof children === "function" ? children({}) : children;
  const own = {
    className: partClassName(styles.panel, className),
    "data-variant": reason,
    "data-layout": placement,
    children:
      reason === "widget" ? (
        <p className={styles.line}>
          {icon && <Icon className={styles.icon} icon={icon} />}
          <span>{title}</span>
        </p>
      ) : (
        <>
          {reason === "first-use" && sample}
          {reason === "seal" && <Seal pose={sealPose} size="empty" />}
          {title != null && reason === "seal" && (
            <InlineOverflow as={Heading} className={styles.title}>
              {title}
            </InlineOverflow>
          )}
          {title != null && reason !== "seal" && (
            <Heading className={styles.title}>{title}</Heading>
          )}
          {reason === "filtered" ? (
            <div className={styles.description}>
              <bdi>{description}</bdi>
              {description != null && action != null && " · "}
              {action}
            </div>
          ) : (
            <>
              {description != null && (
                <div className={styles.description} dir="auto">
                  {description}
                </div>
              )}
              {details}
              {action != null && <div className={styles.action}>{action}</div>}
            </>
          )}
          {reason === "filtered" && details}
        </>
      ),
  };
  return renderElement("div", mergeProps(own, props), render);
}
