import { useId, type ReactNode } from "react";
import styles from "./limit-line.module.css";

export type LimitMeterProps = {
  label: string;
  used: number;
  limit: number;
  reading: string;
  legend: string;
  children?: ReactNode;
};

function clamp(value: number, max: number) {
  return Number.isFinite(value) ? Math.min(Math.max(0, value), max) : 0;
}

export function LimitMeter({
  label,
  used,
  limit,
  reading,
  legend,
  children,
}: LimitMeterProps) {
  const labelId = useId();
  const legendId = useId();
  const range = Number.isFinite(limit) && limit > 0 ? limit : 1;
  const value = clamp(used, range);

  return (
    <div className={styles.meter}>
      <div className={styles.meterHead}>
        <strong id={labelId}>{label}</strong>
        <span className={styles.reading}>{reading}</span>
      </div>
      <div
        className={styles.track}
        role="meter"
        aria-labelledby={labelId}
        aria-describedby={legendId}
        aria-valuemin={0}
        aria-valuemax={range}
        aria-valuenow={value}
        aria-valuetext={reading}
      >
        <span
          aria-hidden="true"
          className={styles.used}
          style={{ inlineSize: `${((value / range) * 100).toString()}%` }}
        />
      </div>
      <p id={legendId} className={styles.consequence}>
        {legend}
      </p>
      {children}
    </div>
  );
}
