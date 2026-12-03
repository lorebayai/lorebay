import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { Delayed } from "../../../primitives/delayed";
import { PopoverTitle } from "../../../primitives/popover";
import { Skeleton } from "../../../primitives/skeleton";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./inbox-panel.module.css";

export type InboxPanelProps = Omit<PartProps<"div">, "title"> & {
  title: ReactNode;
  status: "loading" | "error" | "empty" | "ready";
  loadingLabel: string;
  actions?: ReactNode;
  empty?: ReactNode;
  error?: ReactNode;
  footer?: ReactNode;
  children?: ReactNode;
};

export function InboxPanel({
  title,
  status,
  loadingLabel,
  actions,
  empty,
  error,
  footer,
  children,
  className,
  render,
  ...props
}: InboxPanelProps) {
  const bodies = {
    ready: (
      <ul role="list" className={styles.list}>
        {children}
      </ul>
    ),
    empty,
    error,
    loading: (
      <div role="status">
        <VisuallyHidden>{loadingLabel}</VisuallyHidden>
        <Delayed aria-hidden="true">
          {[1, 2, 3].map((row) => (
            <div key={row} className={styles.skeletonRow}>
              <Skeleton shape="circle" className={styles.skeletonIcon} />
              <div className={styles.skeletonLines}>
                <Skeleton />
                <Skeleton className={styles.skeletonShortLine} />
              </div>
            </div>
          ))}
        </Delayed>
      </div>
    ),
  };

  const own = {
    className: partClassName(styles.panel, className),
    children: (
      <>
        <header className={styles.header}>
          <PopoverTitle>{title}</PopoverTitle>
          {actions != null && <div className={styles.actions}>{actions}</div>}
        </header>
        <div className={styles.body}>{bodies[status]}</div>
        {footer != null && <footer className={styles.footer}>{footer}</footer>}
      </>
    ),
  };

  return renderElement("div", mergeProps(own, props), render);
}
