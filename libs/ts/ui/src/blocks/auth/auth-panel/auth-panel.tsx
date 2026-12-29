import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { Logo } from "../../../brand/logo";
import { FocusedPage } from "../../../patterns/focused-page";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./auth-panel.module.css";

export type AuthPanelProps = Omit<PartProps<"div">, "title"> & {
  title: ReactNode;
  description?: ReactNode;
  picture?: ReactNode;
  footer?: ReactNode;
  bottom?: ReactNode;
  children?: ReactNode;
  fullScreen?: boolean;
  align?: "top" | "center";
  /** Announce a change without making the form a live region. */
  status?: string;
};

export function AuthPanel({
  title,
  description,
  picture,
  footer,
  bottom,
  children,
  fullScreen = false,
  align = "top",
  status,
  render,
  className,
  ...props
}: AuthPanelProps) {
  if (fullScreen) {
    return (
      <FocusedPage
        {...(props as PartProps<"main">)}
        className={partClassName(styles.focused, className)}
        fullScreen
        align={align}
        brand={<Logo size="lg" />}
        trust={picture}
        title={
          <h1 className={styles.title}>
            <span className={styles.titleText}>{title}</span>
          </h1>
        }
        description={description}
        footer={footer}
        bottom={bottom}
        status={status ?? ""}
        render={render}
      >
        {children != null && <div className={styles.content}>{children}</div>}
      </FocusedPage>
    );
  }

  const content = (
    <>
      <div className={styles.logo}>
        <Logo size="lg" />
      </div>
      {picture != null && <div className={styles.picture}>{picture}</div>}
      <div className={styles.heading}>
        <h1 className={styles.title}>{title}</h1>
        {description != null && (
          <div className={styles.description}>{description}</div>
        )}
      </div>
      {children != null && <div className={styles.content}>{children}</div>}
      {footer != null && <div className={styles.footer}>{footer}</div>}
      {status != null && (
        <VisuallyHidden role="status">{status}</VisuallyHidden>
      )}
    </>
  );

  return renderElement(
    "div",
    mergeProps(
      { className: partClassName(styles.panel, className), children: content },
      props,
    ),
    render,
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
