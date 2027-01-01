import {
  Meter as UiMeter,
  MeterLabel as UiMeterLabel,
  MeterTrack as UiMeterTrack,
  MeterIndicator as UiMeterIndicator,
} from "@ui-sdk/react/meter";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import styles from "./meter.module.css";

export { MeterValue, type MeterValueProps } from "./meter-value";
export type MeterProps = Omit<ComponentProps<typeof UiMeter>, "className"> & {
  className?: string;
  tone?: "default" | "warning" | "danger";
  presentation?: "default" | "compact" | "goal";
  animate?: boolean;
};
export function Meter({
  className,
  tone = "default",
  presentation = "default",
  animate,
  ...props
}: MeterProps) {
  return (
    <UiMeter
      {...props}
      className={cx(styles.meter, className)}
      data-variant={tone}
      data-presentation={presentation}
      data-animate={animate || undefined}
      data-filled={props.value > (props.min ?? 0) || undefined}
    />
  );
}
export type MeterLabelProps = Omit<
  ComponentProps<typeof UiMeterLabel>,
  "className"
> & { className?: string };
export function MeterLabel({ className, ...props }: MeterLabelProps) {
  return <UiMeterLabel {...props} className={cx(styles.label, className)} />;
}
export type MeterTrackProps = Omit<
  ComponentProps<typeof UiMeterTrack>,
  "className"
> & { className?: string };
export function MeterTrack({ className, ...props }: MeterTrackProps) {
  return <UiMeterTrack {...props} className={cx(styles.track, className)} />;
}
export type MeterIndicatorProps = Omit<
  ComponentProps<typeof UiMeterIndicator>,
  "className"
> & { className?: string };
export function MeterIndicator({ className, ...props }: MeterIndicatorProps) {
  return (
    <UiMeterIndicator {...props} className={cx(styles.indicator, className)} />
  );
}
