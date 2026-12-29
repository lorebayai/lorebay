import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Check, ChevronRight, Lock } from "lucide-react";
import { useId, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import { Spinner } from "../../primitives/spinner";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { InlineOverflow } from "../../styles/inline-overflow";
import { partClassName } from "../../styles/part-class-name";
import styles from "./settings-row.module.css";

export type SettingsRowProps = Omit<PartProps<"div">, "children"> & {
  variant?: "columns" | "stacked" | "profile" | "sign-in" | "membership";
  stackValue?: boolean;
  value: ReactNode;
  hint?: ReactNode;
  /** Turns the entire row into a single tappable button (with trailing chevron). */
  onActivate?: () => void;
  /** Turns the entire row into a single link (with trailing chevron). */
  href?: string;
  /** Optional ref-less data attributes/props forwarded to the interactive trigger when `onActivate`/`href` is set. */
  activateLabel?: string;
  activateDisabled?: boolean;
  activateId?: string;
} & (
    | { label: ReactNode; leading?: ReactNode; empty?: false }
    | { label?: never; leading?: never; empty: true }
  ) &
  (
    | {
        action?: ReactNode;
        saveState?: "saving" | "saved";
        saveAnnouncement?: string;
        reason?: never;
      }
    | {
        reason: string;
        action?: never;
        saveState?: never;
        saveAnnouncement?: never;
      }
  );

/** A card's rows, sharing one label column as wide as its longest label. */
export function SettingsRows({
  className,
  render,
  ...props
}: PartProps<"div">) {
  const own = { className: partClassName(styles.rows, className) };
  return renderElement("div", mergeProps(own, props), render);
}

export function SettingsRow({
  variant = "columns",
  stackValue,
  label,
  leading,
  value,
  hint,
  onActivate,
  href,
  activateLabel,
  activateDisabled,
  activateId,
  action,
  reason,
  empty,
  saveState,
  saveAnnouncement,
  className,
  render,
  ...props
}: SettingsRowProps) {
  const t = useTranslations();
  const valueId = useId();
  const interactive = Boolean(onActivate || href);
  const statusText =
    saveState === "saved"
      ? t("ui.patterns.settingsRow.saved")
      : t("ui.patterns.settingsRow.saving");
  const hasValue = value != null && value !== "";
  const describedByValue = interactive && (hasValue || hint != null);
  const inner = (
    <>
      {!empty && (
        <div className={styles.label}>
          {leading != null && <span className={styles.leading}>{leading}</span>}
          {variant === "columns" && hint != null ? (
            <div className={styles.labelCopy}>
              {interactive ? (
                <span className={styles.labelText}>{label}</span>
              ) : (
                <InlineOverflow as="span" className={styles.labelText}>
                  {label}
                </InlineOverflow>
              )}
              <div className={styles.hint}>{hint}</div>
            </div>
          ) : variant === "membership" ? (
            <InlineOverflow as="span" className={styles.membershipName}>
              {label}
            </InlineOverflow>
          ) : interactive ? (
            <span className={styles.labelText}>{label}</span>
          ) : (
            <InlineOverflow as="span" className={styles.labelText}>
              {label}
            </InlineOverflow>
          )}
        </div>
      )}
      {interactive ? (
        <div
          id={describedByValue ? valueId : undefined}
          className={styles.value}
        >
          {typeof value === "string" || typeof value === "number" ? (
            <bdi>{value}</bdi>
          ) : (
            value
          )}
          {hint != null && (empty || variant !== "columns") && (
            <div className={styles.hint}>{hint}</div>
          )}
        </div>
      ) : (
        <InlineOverflow as="div" className={styles.value}>
          {typeof value === "string" || typeof value === "number" ? (
            <bdi>{value}</bdi>
          ) : (
            value
          )}
          {hint != null && (empty || variant !== "columns") && (
            <div className={styles.hint}>{hint}</div>
          )}
        </InlineOverflow>
      )}
      {reason != null ? (
        <p className={styles.reason}>
          <Icon className={styles.reasonIcon} icon={Lock} />
          <span>{reason}</span>
        </p>
      ) : interactive ? (
        <div className={styles.action} data-slot="settings-row-action">
          <Icon className={styles.chevron} icon={ChevronRight} />
        </div>
      ) : (
        (action != null || saveState != null) && (
          <div className={styles.action} data-slot="settings-row-action">
            {saveState != null && (
              <span
                className={styles.status}
                data-state={saveState}
                key={saveState}
                aria-hidden="true"
              >
                {saveState === "saved" ? (
                  <Icon className={styles.statusIcon} icon={Check} />
                ) : (
                  <Spinner className={styles.spinner} />
                )}
                {statusText}
              </span>
            )}
            {action}
          </div>
        )
      )}
    </>
  );
  const own = {
    className: partClassName(styles.row, className),
    "data-variant": variant,
    "data-value": value != null && value !== "" ? "" : undefined,
    "data-stack-value": stackValue ? "" : undefined,
    "data-empty": empty ? "" : undefined,
    "data-leading": leading != null ? "" : undefined,
    "data-interactive": interactive ? "" : undefined,
    children: (
      <>
        {interactive ? (
          href && !activateDisabled ? (
            <a
              href={href}
              className={styles.activate}
              data-slot="settings-row-content"
              data-profile-edit={activateId}
              aria-label={activateLabel}
              aria-describedby={describedByValue ? valueId : undefined}
              onClick={
                onActivate
                  ? (event) => {
                      if (
                        event.defaultPrevented ||
                        event.button !== 0 ||
                        event.metaKey ||
                        event.ctrlKey ||
                        event.altKey ||
                        event.shiftKey
                      )
                        return;
                      event.preventDefault();
                      onActivate();
                    }
                  : undefined
              }
            >
              {inner}
            </a>
          ) : (
            <button
              type="button"
              className={styles.activate}
              data-slot="settings-row-content"
              data-profile-edit={activateId}
              aria-label={activateLabel}
              aria-describedby={describedByValue ? valueId : undefined}
              aria-disabled={activateDisabled || undefined}
              onClick={() => {
                if (!activateDisabled) onActivate?.();
              }}
            >
              {inner}
            </button>
          )
        ) : (
          <div className={styles.content} data-slot="settings-row-content">
            {inner}
          </div>
        )}
        <VisuallyHidden role="status">
          {saveState != null ? (saveAnnouncement ?? statusText) : ""}
        </VisuallyHidden>
      </>
    ),
  };

  return renderElement("div", mergeProps(own, props), render);
}
