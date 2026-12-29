import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { Card } from "../../primitives/card";
import { Tray } from "../../primitives/tray";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { partClassName } from "../../styles/part-class-name";
import { InlineOverflow } from "../../styles/inline-overflow";
import { FocusedPageActions } from "./focused-page-actions";
import styles from "./focused-page.module.css";

export type FocusedPageProps = Omit<PartProps<"main">, "title" | "children"> & {
  brand: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  fullScreen?: boolean;
  appearance?: "default" | "decision" | "record" | "outcome" | "sheet";
  /** Draws the content without a card in a centered 412px column with the footer at the bottom. */
  bare?: boolean;
  /** The way back, at the start of the line above a sheet; `brand` ends that line. */
  back?: ReactNode;
  width?: "standard" | "wide" | "reading";
  variant?: "centered" | "leading";
  titleSize?: "headline" | "section";
  trust?: ReactNode;
  children?: ReactNode;
  primaryAction?: ReactNode;
  secondaryAction?: ReactNode;
  actionLayout?: "row" | "stack";
  footer?: ReactNode;
  /** Announces a change without a live region on page content; false adds none, for a page with its own. */
  status?: string | false;
};

export function FocusedPage({
  render,
  className,
  brand,
  title,
  description,
  fullScreen = false,
  appearance = "default",
  bare = false,
  back,
  width = "standard",
  variant = "centered",
  titleSize = variant === "leading" ? "section" : "headline",
  trust,
  children,
  primaryAction,
  secondaryAction,
  actionLayout = "row",
  footer,
  status,
  ...props
}: FocusedPageProps) {
  const decision = appearance === "decision";
  const sheet = appearance === "sheet";
  return renderElement(
    "main",
    mergeProps(
      {
        className: partClassName(styles.page, className),
        "data-variant": variant,
        "data-size": titleSize,
        "data-full-screen": fullScreen || undefined,
        "data-width": width,
        "data-appearance": appearance === "default" ? undefined : appearance,
        "data-bare": bare || undefined,
        children: (
          <div className={styles.layout}>
            {sheet ? (
              <div className={styles.head}>
                {back}
                <div className={styles.headBrand}>{brand}</div>
              </div>
            ) : (
              !decision && <div className={styles.brand}>{brand}</div>
            )}
            <div className={styles.center}>
              <Tray className={styles.tray}>
                <Card className={styles.card}>
                  {decision && brand && (
                    <div className={styles.cardBrand}>{brand}</div>
                  )}
                  {trust && <div className={styles.trust}>{trust}</div>}
                  <InlineOverflow as="div" className={styles.title}>
                    {title}
                  </InlineOverflow>
                  {description != null && (
                    <div className={styles.description}>{description}</div>
                  )}
                  {children}
                  {(primaryAction || secondaryAction) && (
                    <FocusedPageActions
                      layout={actionLayout}
                      primary={primaryAction}
                      secondary={secondaryAction}
                    />
                  )}
                  {footer != null && (
                    <div className={styles.footer}>{footer}</div>
                  )}
                  {status !== false && (
                    <VisuallyHidden role="status">{status}</VisuallyHidden>
                  )}
                </Card>
              </Tray>
            </div>
          </div>
        ),
      },
      props,
    ),
    render,
  );
}
