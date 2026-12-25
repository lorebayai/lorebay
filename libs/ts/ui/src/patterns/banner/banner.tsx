"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useOverflowProps } from "../../styles/overflow";
import {
  CircleAlert,
  CircleCheck,
  Clock,
  Info,
  TriangleAlert,
  X,
  type LucideIcon,
} from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { Spot, type SpotName } from "../../brand/spots";
import { Icon } from "../../icon";
import { IconButton } from "../../primitives/icon-button";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { partClassName } from "../../styles/part-class-name";
import styles from "./banner.module.css";

type BannerTone =
  "info" | "neutral" | "stale" | "success" | "warning" | "danger";

export type BannerProps = Omit<PartProps<"div">, "title"> & {
  tone: BannerTone;
  title: ReactNode;
  titleElement?: "h3" | "span";
  children?: ReactNode;
  detail?: ReactNode;
  actions?: ReactNode;
  icon?: LucideIcon;
  placement?: "column" | "page-edge";
  layout?: "inline" | "stacked";
  surface?: "default" | "sunken";
  /** Request a focus destination, with the next available control as a fallback. */
  dismissFocusTarget?: () => HTMLElement | null;
  /**
   * Called once when someone presses the X that `dismissFocusTarget` draws. Keep the banner
   * mounted after the call: removing it at once skips the collapse and the announcement.
   */
  onDismiss?: () => void;
  dismissLabel?: string;
  /** Announced after dismissal. */
  dismissedAnnouncement?: string;
  /** Omit on a second banner because each view can show at most one spot. */
  spot?: SpotName;
};

const icons = {
  info: Info,
  neutral: Info,
  stale: Clock,
  success: CircleCheck,
  warning: TriangleAlert,
  danger: CircleAlert,
};

function moveDismissedBannerFocus(
  root: HTMLElement,
  target: HTMLElement | null,
) {
  const document = root.ownerDocument;
  const focus = (candidate: HTMLElement | null) => {
    if (
      !candidate?.isConnected ||
      candidate.ownerDocument !== document ||
      root.contains(candidate)
    ) {
      return false;
    }

    candidate.focus();
    return document.activeElement === candidate;
  };

  if (focus(target)) return;

  const controls = Array.from(
    document.querySelectorAll<HTMLElement>(
      "a[href], area[href], button, input, select, textarea, summary, iframe, [contenteditable], [tabindex]",
    ),
  ).filter(
    (element) =>
      element.tabIndex >= 0 &&
      !root.contains(element) &&
      !element.closest('[inert], [hidden], [aria-disabled="true"]') &&
      !element.matches(":disabled"),
  );
  const next = controls.findIndex(
    (element) =>
      root.compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING,
  );

  if (next >= 0 && controls.slice(next).some(focus)) return;
  if (controls.slice(0, next >= 0 ? next : controls.length).some(focus)) return;

  const active = document.activeElement;
  if (active instanceof HTMLElement && root.contains(active)) active.blur();
}

export function Banner({
  tone,
  title,
  titleElement: Title = "h3",
  children,
  detail,
  actions,
  icon = icons[tone],
  placement = "column",
  layout = "inline",
  surface = "default",
  dismissFocusTarget,
  onDismiss,
  dismissLabel,
  dismissedAnnouncement,
  spot,
  render,
  className,
  ...props
}: BannerProps) {
  const t = useTranslations();
  const resolvedDismissLabel = dismissLabel ?? t("ui.patterns.banner.dismiss");
  const resolvedDismissedAnnouncement =
    dismissedAnnouncement ?? t("ui.patterns.banner.dismissed");
  const clipper = useRef<HTMLDivElement>(null);
  const scrollingText = useOverflowProps("inline");
  const [dismissed, setDismissed] = useState(false);

  useLayoutEffect(() => {
    if (!dismissed) return;

    const root = clipper.current?.parentElement;
    // Custom render elements can supply their own tabIndex.
    if (root && root.tabIndex >= 0) root.tabIndex = -1;
  });

  const dismissButton = dismissFocusTarget && (
    <IconButton
      icon={X}
      label={resolvedDismissLabel}
      size="sm"
      className={styles.dismiss}
      onClick={() => {
        const root = clipper.current?.parentElement;
        if (root) moveDismissedBannerFocus(root, dismissFocusTarget());
        setDismissed(true);
        onDismiss?.();
      }}
    />
  );

  const own = {
    className: partClassName(styles.container, className),
    "data-slot": "banner",
    "data-variant": tone,
    "data-tone": tone,
    "data-placement": placement,
    "data-surface": surface,
    "data-dismissed": dismissed || undefined,
    children: (
      <>
        <div ref={clipper} className={styles.clipper} inert={dismissed}>
          {layout === "stacked" ? (
            <div className={styles.stacked} data-tone={tone}>
              <Icon icon={icon} size="md" className={styles.stackedIcon} />
              <div className={styles.stackedContent}>
                <div role="status" className={styles.stackedMessage}>
                  <Title className={styles.stackedTitle}>{title}</Title>
                  {children != null && <div>{children}</div>}
                  {detail != null && <div>{detail}</div>}
                </div>
                {actions != null && (
                  <div className={styles.stackedActions}>{actions}</div>
                )}
              </div>
              {spot && (
                <Spot name={spot} size="md" className={styles.stackedSpot} />
              )}
              {dismissButton}
            </div>
          ) : (
            <div className={styles.banner}>
              <span className={styles.icon}>
                <Icon icon={icon} />
              </span>
              <div className={styles.text} role="status" {...scrollingText}>
                <Title className={styles.title}>{title}</Title>
                {children != null && <> {children}</>}
                {detail != null && <div>{detail}</div>}
              </div>
              {(actions != null || spot) && (
                <div className={styles.actions}>
                  {actions}
                  {spot && (
                    <Spot name={spot} size="md" className={styles.spot} />
                  )}
                </div>
              )}
              {dismissButton}
            </div>
          )}
        </div>
        {dismissFocusTarget && (
          <VisuallyHidden role="status">
            {dismissed ? resolvedDismissedAnnouncement : ""}
          </VisuallyHidden>
        )}
      </>
    ),
  };

  return renderElement("div", mergeProps(own, props), render);
}
