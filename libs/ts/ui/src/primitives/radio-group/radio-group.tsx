"use client";

import {
  Radio as UiRadio,
  RadioGroup as UiRadioGroup,
  RadioIndicator as UiRadioIndicator,
} from "@ui-sdk/react/radio";
import { Lock, type LucideIcon } from "lucide-react";
import {
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  type ComponentProps,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import styles from "./radio-group.module.css";

export type RadioGroupProps = Omit<
  ComponentProps<typeof UiRadioGroup>,
  "className"
> & {
  className?: string;
  variant?: "rows" | "cards";
  size?: "default" | "phone";
  /** Puts a card's icon beside its copy instead of above it. */
  layout?: "inline";
};

export function RadioGroup({
  className,
  variant = "rows",
  size = "default",
  layout,
  ...props
}: RadioGroupProps) {
  return (
    <UiRadioGroup
      {...props}
      className={cx(styles.group, className)}
      data-variant={variant}
      data-size={size}
      data-layout={layout}
    />
  );
}

export type RadioProps = Omit<ComponentProps<typeof UiRadio>, "className"> & {
  className?: string;
};

export function Radio({ className, ...props }: RadioProps) {
  return <UiRadio {...props} className={cx(styles.radio, className)} />;
}

export type RadioIndicatorProps = Omit<
  ComponentProps<typeof UiRadioIndicator>,
  "className"
> & { className?: string };

export function RadioIndicator({ className, ...props }: RadioIndicatorProps) {
  return (
    <UiRadioIndicator {...props} className={cx(styles.indicator, className)} />
  );
}

export type NativeRadioGroupProps = {
  "aria-labelledby": string;
  name: string;
  form?: string;
  options: readonly { value: string; label: string; description?: ReactNode }[];
  defaultValue?: string;
  disabled?: boolean;
  /** Receives a choice made before the page's script ran. */
  onPicked?: (value: string) => void;
};

/** The rows of a RadioGroup as the browser's own radios, for a form that works without script. */
export function NativeRadioGroup({
  name,
  form,
  options,
  defaultValue,
  disabled,
  onPicked,
  ...props
}: NativeRadioGroupProps) {
  const id = useId();
  const group = useRef<HTMLDivElement>(null);
  const reportPick = useEffectEvent(() => {
    const picked =
      group.current?.querySelector<HTMLInputElement>("input:checked")?.value;
    if (picked !== undefined && picked !== defaultValue) onPicked?.(picked);
  });
  // The page swaps in its styled control right after hydration, so report before that.
  useLayoutEffect(() => {
    reportPick();
  }, []);

  return (
    <div
      {...props}
      ref={group}
      role="radiogroup"
      className={styles.group}
      data-variant="rows"
    >
      {options.map(({ value, label, description }) => {
        const labelId = `${id}-${value}-label`;
        const descriptionId = `${id}-${value}-description`;
        return (
          <label
            key={value}
            className={styles.option}
            htmlFor={`${id}-${value}`}
          >
            <input
              id={`${id}-${value}`}
              type="radio"
              className={styles.radio}
              name={name}
              form={form}
              value={value}
              defaultChecked={value === defaultValue}
              disabled={disabled}
              aria-labelledby={labelId}
              aria-describedby={description != null ? descriptionId : undefined}
            />
            <span className={styles.copy}>
              <span id={labelId} className={styles.label}>
                {label}
              </span>
              {description != null && (
                <span id={descriptionId} className={styles.description}>
                  {description}
                </span>
              )}
            </span>
          </label>
        );
      })}
    </div>
  );
}

export type RadioOptionProps = Pick<RadioProps, "value" | "disabled"> & {
  label: string;
  description?: ReactNode;
  disabledReason?: string;
  icon?: LucideIcon;
  meta?: ReactNode;
  /** Fields that open inside the chosen card, below its label. */
  detail?: ReactNode;
};

export function RadioOption({
  value,
  label,
  description,
  disabled,
  disabledReason,
  icon,
  meta,
  detail,
}: RadioOptionProps) {
  const id = useId();
  const labelId = `${id}-label`;
  const descriptionId = `${id}-description`;
  const reasonId = `${id}-reason`;
  const metaId = `${id}-meta`;
  const describedBy = [
    description != null && descriptionId,
    disabledReason && reasonId,
    meta != null && metaId,
  ]
    .filter(Boolean)
    .join(" ");

  // One wrapper for every option, so opening a detail never remounts the focused radio.
  return (
    <div
      className={styles.optionCard}
      data-detail={detail != null || undefined}
    >
      <label className={styles.option} htmlFor={id}>
        <Radio
          id={id}
          value={value}
          disabled={disabled}
          aria-labelledby={labelId}
          aria-describedby={describedBy || undefined}
        >
          <RadioIndicator />
        </Radio>
        {icon && (
          <span className={styles.icon}>
            <Icon icon={icon} />
          </span>
        )}
        <span className={styles.copy}>
          <span id={labelId} className={styles.label}>
            {label}
          </span>
          {description != null && (
            <span id={descriptionId} className={styles.description}>
              {description}
            </span>
          )}
          {disabledReason && (
            <span id={reasonId} className={styles.reason}>
              <Icon icon={Lock} />
              <span>{disabledReason}</span>
            </span>
          )}
        </span>
        {meta != null && (
          <span id={metaId} className={styles.meta}>
            {meta}
          </span>
        )}
      </label>
      {detail != null && <div className={styles.detail}>{detail}</div>}
    </div>
  );
}
