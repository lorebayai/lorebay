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
  brand?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  fullScreen?: boolean;
  appearance?: "default" | "decision" | "record" | "outcome" | "sheet";
  /** Aligns the main column to the vertical center (for sent/ended/empty states). */
  align?: "top" | "center";
  /** Pins primary/secondary actions to the bottom on phones (for read/copy pages only). */
  pinPhoneActions?: boolean;
  /** Viewport-bottom slot on cardless outside-app pages (e.g., language switcher). */
  bottom?: ReactNode;
  /** Draws the content without a card in a centered 412px column with the footer at the bottom. */
  bare?: boolean;
  /** The way back, at the start of the line above a sheet; `brand` ends that line. */
  back?: ReactNode;
  width?: "standard" | "wide" | "reading" | "question" | "slim";
  variant?: "centered" | "leading";
  titleSize?: "headline" | "section";
  trust?: ReactNode;
  /** Preview shown before the card inside its tray. */
  beforeCard?: ReactNode;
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
  align = "top",
  pinPhoneActions = false,
  bottom,
  bare = false,
  back,
  width = "standard",
  variant = "centered",
  titleSize = variant === "leading" ? "section" : "headline",
  trust,
  beforeCard,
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
  const record = appearance === "record";
  const carded = sheet || record;
  const body = (
    <>
      {trust && <div className={styles.trust}>{trust}</div>}
      <InlineOverflow as="div" className={styles.title}>
        {title}
      </InlineOverflow>
      {description != null && (
        <div
          className={styles.description}
          data-slot="focused-page-description"
        >
          {description}
        </div>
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
        <div className={styles.footer} data-slot="focused-page-footer">
          {footer}
        </div>
      )}
      {status !== false && (
        <VisuallyHidden role="status">{status}</VisuallyHidden>
      )}
    </>
  );
  return renderElement(
    fullScreen ? "main" : "section",
    mergeProps(
      {
        className: partClassName(styles.page, className),
        "data-variant": variant,
        "data-size": titleSize,
        "data-full-screen": fullScreen || undefined,
        "data-width": width,
        "data-appearance": appearance === "default" ? undefined : appearance,
        "data-align": align === "center" || bare ? "center" : undefined,
        "data-pin-phone-actions": pinPhoneActions || undefined,
        "data-bare": bare || undefined,
        children: (
          <div className={styles.layout} data-slot="focused-page-layout">
            {sheet
              ? (back != null || brand != null) && (
                  <div className={styles.head} data-slot="focused-page-head">
                    {back}
                    {brand != null && (
                      <div className={styles.headBrand}>{brand}</div>
                    )}
                  </div>
                )
              : carded
                ? brand != null && (
                    <div
                      className={styles.brand}
                      data-slot="focused-page-brand"
                    >
                      {brand}
                    </div>
                  )
                : brand != null && (
                    <div
                      className={styles.brand}
                      data-slot="focused-page-brand"
                    >
                      {brand}
                    </div>
                  )}
            <div className={styles.center} data-slot="focused-page-center">
              {carded ? (
                <Tray className={styles.tray} data-slot="focused-page-tray">
                  {beforeCard}
                  <Card className={styles.card} data-slot="focused-page-card">
                    {body}
                  </Card>
                </Tray>
              ) : (
                <div
                  className={styles.bare}
                  data-decision={decision || undefined}
                >
                  {body}
                </div>
              )}
            </div>
            {!carded && bottom != null && (
              <div className={styles.bottom}>{bottom}</div>
            )}
          </div>
        ),
      },
      props,
    ),
    render,
  );
}
