"use client";

import { useTranslations } from "#translator";
import { MeterValue as UiMeterValue } from "@ui-sdk/react/meter";
import { CircleAlert, TriangleAlert } from "lucide-react";
import type { ComponentProps } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import styles from "./meter.module.css";

export type MeterValueProps = Omit<
  ComponentProps<typeof UiMeterValue>,
  "className"
> & { className?: string; warningLabel?: string; criticalLabel?: string };
export function MeterValue({
  className,
  children,
  warningLabel,
  criticalLabel,
  ...props
}: MeterValueProps) {
  const t = useTranslations();
  const warningText = warningLabel ?? t("ui.primitives.meterValue.warning");
  const criticalText = criticalLabel ?? t("ui.primitives.meterValue.critical");
  return (
    <UiMeterValue {...props} className={cx(styles.value, className)}>
      {(state) => (
        <>
          {typeof children === "function"
            ? children(state)
            : (children ?? state.text)}
          <span className={styles.warning}>
            <Icon icon={TriangleAlert} />
            {warningText}
          </span>
          <span className={styles.danger}>
            <Icon icon={CircleAlert} />
            {criticalText}
          </span>
        </>
      )}
    </UiMeterValue>
  );
}
