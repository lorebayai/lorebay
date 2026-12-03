import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { Logo } from "../../../brand/logo";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./auth-panel.module.css";

export type AuthPanelProps = Omit<PartProps<"div">, "title"> & {
  title: ReactNode;
  description?: ReactNode;
  picture?: ReactNode;
  footer?: ReactNode;
  children?: ReactNode;
  fullScreen?: boolean;
  /** Announce a change without making the form a live region. */
  status?: string;
};

export function AuthPanel({
  title,
  description,
  picture,
  footer,
  children,
  fullScreen = false,
  status,
  render,
  className,
  ...props
}: AuthPanelProps) {
  const content = (
    <>
      <div className={styles.logo}>
        <Logo size="lg" />
      </div>
      {picture != null && <div className={styles.picture}>{picture}</div>}
      <div className={styles.heading}>
        <h1 className={styles.title}>
          {fullScreen ? (
            <span className={styles.titleText}>{title}</span>
          ) : (
            title
          )}
        </h1>
        {description != null && (
          <div className={styles.description}>{description}</div>
        )}
      </div>
      {children != null && <div className={styles.content}>{children}</div>}
      {footer != null && <div className={styles.footer}>{footer}</div>}
      {(fullScreen || status != null) && (
        <VisuallyHidden role="status">{status}</VisuallyHidden>
      )}
    </>
  );
  const own = fullScreen
    ? {
        className: partClassName(styles.frame, className),
        children: (
          <div className={styles.layout}>
            <div className={styles.panel}>{content}</div>
          </div>
        ),
      }
    : { className: partClassName(styles.panel, className), children: content };

  return renderElement(
    "div",
    mergeProps(own, props),
    render ?? (fullScreen ? <main /> : undefined),
  );
}

export function AuthPanelFieldLabel({
  children,
  aside,
}: {
  children: ReactNode;
  aside?: ReactNode;
}) {
  return (
    <div className={styles.labelRow}>
      {children}
      {aside != null && <span className={styles.recovery}>{aside}</span>}
    </div>
  );
}
