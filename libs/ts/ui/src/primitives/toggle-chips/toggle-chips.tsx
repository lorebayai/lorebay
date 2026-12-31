"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Toggle, ToggleIcon } from "@ui-sdk/react/toggle";
import { Check, ChevronDown, SlidersHorizontal, X } from "lucide-react";
import {
  useCallback,
  type ComponentProps,
  type ReactNode,
  type UIEvent,
} from "react";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import styles from "./toggle-chips.module.css";

export type ToggleChipsProps = PartProps<"div"> & {
  variant?: "wrap" | "scroll";
};

function updateScrollEdges(viewport: HTMLDivElement) {
  const position = Math.abs(viewport.scrollLeft);
  const max = viewport.scrollWidth - viewport.clientWidth;
  viewport.toggleAttribute("data-fade-start", position > 1);
  viewport.toggleAttribute("data-fade-end", position < max - 1);
  viewport.toggleAttribute(
    "data-fade-rtl",
    getComputedStyle(viewport).direction === "rtl",
  );
}

export function ToggleChips({
  variant = "wrap",
  children,
  className,
  render,
  ...props
}: ToggleChipsProps) {
  const observeScrollWidth = useCallback((viewport: HTMLDivElement | null) => {
    if (!viewport) return;
    const update = () => {
      updateScrollEdges(viewport);
    };
    const observer = new ResizeObserver(update);
    observer.observe(viewport);
    if (viewport.firstElementChild)
      observer.observe(viewport.firstElementChild);
    update();
    return () => {
      observer.disconnect();
    };
  }, []);
  const content = typeof children === "function" ? children({}) : children;

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.row, className),
        "data-variant": variant,
        ...(variant === "scroll"
          ? {
              ref: observeScrollWidth,
              onScroll: (event: UIEvent<HTMLDivElement>) => {
                updateScrollEdges(event.currentTarget);
              },
              children: <div className={styles.strip}>{content}</div>,
            }
          : { children: content }),
      },
      props,
    ),
    render,
  );
}

export type FilterChipProps = Omit<
  PartProps<"button">,
  "children" | "value"
> & {
  label: string;
  value?: string;
  leading?: ReactNode;
  size?: "default" | "phone";
  onClear?: () => void;
  clearLabel?: string;
};

export function FilterChip({
  label,
  value,
  leading,
  size = "default",
  onClear,
  clearLabel,
  disabled,
  className,
  render,
  ...props
}: FilterChipProps) {
  const t = useTranslations();
  const formats = useFormats();
  const active = value !== undefined || onClear !== undefined;
  const clearText =
    clearLabel ??
    t("ui.compositions.toggleChips.removeFilter", {
      label: `\u2068${label}\u2069`,
    });
  const name =
    value === undefined
      ? label
      : t("ui.compositions.toggleChips.labelValue", {
          label: `\u2068${label}\u2069`,
          value: `\u2068${value}\u2069`,
        });
  const filterLabel = formats.locale.startsWith("en")
    ? label.toLowerCase()
    : label;
  return (
    <span
      className={styles.filter}
      data-size={size}
      data-active={active || undefined}
    >
      {renderElement(
        "button",
        mergeProps(
          {
            type: "button",
            disabled,
            className: partClassName(styles.trigger, className),
            "aria-label": active
              ? t("ui.compositions.toggleChips.change", {
                  name: `\u2068${name}\u2069`,
                })
              : t("ui.compositions.toggleChips.filterBy", {
                  label: `\u2068${filterLabel}\u2069`,
                }),
            title: active ? name : undefined,
            children: (
              <>
                <span className={styles.field}>
                  {value !== undefined
                    ? t("ui.compositions.toggleChips.fieldLabel", { label })
                    : label}
                </span>
                {leading && (
                  <span className={styles.leading} aria-hidden="true">
                    {leading}
                  </span>
                )}
                {value !== undefined && (
                  <span className={styles.value}>{value}</span>
                )}
                {!active && (
                  <Icon icon={ChevronDown} className={styles.smallIcon} />
                )}
              </>
            ),
          },
          nativeFocusOriginProps,
          props,
        ),
        render,
      )}
      {onClear && (
        <button
          {...nativeFocusOriginProps}
          type="button"
          disabled={disabled}
          className={styles.remove}
          aria-label={clearText}
          onClick={(event) => {
            const trigger = event.currentTarget.previousElementSibling;
            if (trigger instanceof HTMLElement)
              trigger.focus({ preventScroll: true });
            onClear();
          }}
        >
          <Icon icon={X} className={styles.smallIcon} />
        </button>
      )}
    </span>
  );
}

export type MoreFiltersChipProps = Omit<PartProps<"button">, "children"> & {
  label: string;
  count?: string | number;
  size?: FilterChipProps["size"];
};

export function MoreFiltersChip({
  label,
  count,
  size = "default",
  className,
  render,
  ...props
}: MoreFiltersChipProps) {
  const formats = useFormats();
  return (
    <span className={styles.filter} data-size={size} data-variant="more">
      {renderElement(
        "button",
        mergeProps(
          {
            type: "button",
            className: partClassName(styles.trigger, className),
            children: (
              <>
                <Icon icon={SlidersHorizontal} />
                <span className={styles.field}>{label}</span>
                {count != null && count !== 0 && (
                  <span className={styles.extra}>
                    {typeof count === "number" ? formats.number(count) : count}
                  </span>
                )}
              </>
            ),
          },
          nativeFocusOriginProps,
          props,
        ),
        render,
      )}
    </span>
  );
}

export type ChoiceChipProps = Omit<
  ComponentProps<typeof Toggle>,
  "className"
> & {
  className?: string;
  leading?: ReactNode;
  count?: string | number;
  size?: FilterChipProps["size"];
};

export function ChoiceChip({
  children,
  className,
  size = "default",
  leading,
  count,
  ...props
}: ChoiceChipProps) {
  const formats = useFormats();
  return (
    <Toggle
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.choice, className)}
      data-size={size}
    >
      {(state) => (
        <>
          <ToggleIcon className={styles.choiceCheck}>
            <Icon icon={Check} className={styles.smallIcon} />
          </ToggleIcon>
          {leading && (
            <span className={styles.choiceLeading} aria-hidden="true">
              {leading}
            </span>
          )}
          <span className={styles.choiceLabel}>
            {typeof children === "function" ? children(state) : children}
          </span>
          {count != null && (
            <>
              {" "}
              <span
                className={styles.count}
                aria-hidden={
                  Boolean(props["aria-label"] || props["aria-labelledby"]) ||
                  undefined
                }
              >
                {typeof count === "number" ? formats.number(count) : count}
              </span>
            </>
          )}
        </>
      )}
    </Toggle>
  );
}
