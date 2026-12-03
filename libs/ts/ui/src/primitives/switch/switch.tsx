"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Switch as UiSwitch,
  SwitchThumb as UiSwitchThumb,
} from "@ui-sdk/react/switch";
import { useId, type ComponentProps } from "react";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import styles from "./switch.module.css";

export type SwitchProps = Omit<ComponentProps<typeof UiSwitch>, "className"> & {
  className?: string;
};

export function Switch({ className, ...props }: SwitchProps) {
  return (
    <UiSwitch
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.switch, className)}
    />
  );
}

export type SwitchThumbProps = Omit<
  ComponentProps<typeof UiSwitchThumb>,
  "className"
> & { className?: string };

export function SwitchThumb({ className, ...props }: SwitchThumbProps) {
  return <UiSwitchThumb {...props} className={cx(styles.thumb, className)} />;
}

export type SwitchRowProps = Omit<PartProps<"div">, "children"> & {
  label: string;
  description?: string;
  variant?: "phone";
} & (
    | { switchProps: SwitchProps; locked?: never }
    | { switchProps?: never; locked: { state: string; reason: string } }
  );

/** A named settings control, or the current state and reason for a managed setting. */
export function SwitchRow({
  label,
  description,
  variant,
  switchProps,
  locked,
  className,
  render,
  ...props
}: SwitchRowProps) {
  const rowId = useId();
  const id = switchProps?.id ?? rowId;
  const descriptionId = description ? `${rowId}-description` : undefined;
  const describedBy = [switchProps?.["aria-describedby"], descriptionId]
    .filter(Boolean)
    .join(" ");

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.row, className),
        "data-variant": variant,
        children: (
          <>
            <div className={styles.words}>
              {locked ? (
                <p className={styles.label}>{label}</p>
              ) : (
                <label className={styles.label} htmlFor={id}>
                  {label}
                </label>
              )}
              {description && (
                <p className={styles.description} id={descriptionId}>
                  {description}
                </p>
              )}
            </div>
            {locked ? (
              <p className={styles.locked}>
                <strong>{locked.state}</strong>
                <span>{locked.reason}</span>
              </p>
            ) : (
              <Switch
                {...switchProps}
                id={id}
                aria-describedby={describedBy || undefined}
              >
                {switchProps.children ?? <SwitchThumb />}
              </Switch>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
