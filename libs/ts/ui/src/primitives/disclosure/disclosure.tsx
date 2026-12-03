"use client";

import {
  Collapsible as UiCollapsible,
  CollapsiblePanel as UiCollapsiblePanel,
  CollapsibleTrigger as UiCollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import { mergeProps } from "@ui-sdk/react/primitive";
import { ChevronDown, ChevronRight } from "lucide-react";
import type { ComponentProps, MouseEvent } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import styles from "./disclosure.module.css";

export type DisclosureProps = Omit<
  ComponentProps<typeof UiCollapsible>,
  "className"
> & { className?: string };

export function Disclosure({ className, ...props }: DisclosureProps) {
  return (
    <UiCollapsible {...props} className={cx(styles.disclosure, className)} />
  );
}

function skipKeyboardMotion(event: MouseEvent<HTMLButtonElement>) {
  const trigger = event.currentTarget;
  const root = trigger.closest('[data-slot="collapsible"]');
  if (!root) return;

  root.toggleAttribute("data-instant", event.detail === 0);
  if (event.detail !== 0) return;

  function restoreMotion() {
    if (!root?.isConnected || !root.hasAttribute("data-instant")) return;

    const panelId = trigger.getAttribute("aria-controls");
    const panel = panelId
      ? trigger.ownerDocument.getElementById(panelId)
      : null;

    // ui-sdk removes the starting style asynchronously after the first paint.
    if (panel?.hasAttribute("data-starting-style")) {
      requestAnimationFrame(restoreMotion);
      return;
    }

    root.removeAttribute("data-instant");
  }

  requestAnimationFrame(restoreMotion);
}

export type DisclosureTriggerProps = Omit<
  ComponentProps<typeof UiCollapsibleTrigger>,
  "className"
> & { className?: string; variant?: "line" | "row" | "inline" | "detail" };

export function DisclosureTrigger({
  className,
  children,
  variant = "line",
  ...props
}: DisclosureTriggerProps) {
  return (
    <UiCollapsibleTrigger
      {...mergeProps(
        nativeFocusOriginProps,
        { onClickCapture: skipKeyboardMotion },
        props,
      )}
      className={cx(styles.trigger, className)}
      data-variant={variant}
    >
      {(state) => (
        <>
          <span className={styles.label}>
            {typeof children === "function" ? children(state) : children}
          </span>
          <Icon
            icon={variant === "detail" ? ChevronDown : ChevronRight}
            className={styles.chevron}
          />
        </>
      )}
    </UiCollapsibleTrigger>
  );
}

export type DisclosurePanelProps = Omit<
  ComponentProps<typeof UiCollapsiblePanel>,
  "className"
> & { className?: string };

export function DisclosurePanel({ className, ...props }: DisclosurePanelProps) {
  return (
    <UiCollapsiblePanel {...props} className={cx(styles.panel, className)} />
  );
}
