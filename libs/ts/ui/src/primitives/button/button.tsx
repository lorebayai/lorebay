"use client";

import { mergeProps } from "@ui-sdk/react/primitive";
import { Button as UiButton } from "@ui-sdk/react/button";
import { Check, type LucideIcon } from "lucide-react";
import type { ComponentProps } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { Spinner } from "../spinner";
import styles from "./button.module.css";

export type ButtonProps = Omit<ComponentProps<typeof UiButton>, "className"> & {
  className?: string;
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "sm" | "md" | "lg" | "touch" | "page-action" | "answer";
  density?: "compact";
  loading?: boolean;
  /** Reserve space for and display a label beside the spinner. */
  loadingLabel?: string;
  /** Reserve space for and display a short visual confirmation when successful. */
  successLabel?: string;
  successful?: boolean;
  leadingIcon?: LucideIcon;
  trailingIcon?: LucideIcon;
};

export function Button({
  className,
  variant = "secondary",
  size = "md",
  density,
  loading = false,
  loadingLabel,
  successLabel,
  successful = false,
  leadingIcon,
  trailingIcon,
  disabled,
  focusableWhenDisabled,
  children,
  ...props
}: ButtonProps) {
  const showingSuccess = successful && Boolean(successLabel);
  return (
    <UiButton
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.button, className)}
      data-variant={variant}
      data-size={size}
      data-density={density}
      data-loading={loading ? "" : undefined}
      data-success={showingSuccess ? "" : undefined}
      disabled={disabled || loading || showingSuccess}
      focusableWhenDisabled={loading || showingSuccess || focusableWhenDisabled}
      aria-busy={loading || props["aria-busy"]}
      pendingAnnouncement={props.pendingAnnouncement ?? loadingLabel}
    >
      {(state) => {
        const showingLoadingLabel = Boolean(
          loadingLabel && (loading || state.pending),
        );
        return (
          <>
            <span
              className={styles.content}
              aria-hidden={showingLoadingLabel || undefined}
            >
              {leadingIcon ? (
                <span className={styles.icon} aria-hidden="true">
                  <Icon icon={leadingIcon} />
                </span>
              ) : null}
              <span className={styles.label}>
                {typeof children === "function" ? children(state) : children}
              </span>
              {trailingIcon ? (
                <span className={styles.icon} aria-hidden="true">
                  <Icon icon={trailingIcon} />
                </span>
              ) : null}
            </span>
            <span className={styles.loading} aria-hidden={!showingLoadingLabel}>
              <Spinner className={styles.spinner} />
              {loadingLabel && (
                <span className={styles.label}>{loadingLabel}</span>
              )}
            </span>
            {successLabel ? (
              <span className={styles.success} aria-hidden="true">
                <Icon icon={Check} />
                <span className={styles.label}>{successLabel}</span>
              </span>
            ) : null}
          </>
        );
      }}
    </UiButton>
  );
}
