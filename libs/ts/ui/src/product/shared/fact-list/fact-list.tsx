import type { ReactNode } from "react";
import { Meter, MeterIndicator, MeterTrack } from "../../../primitives/meter";
import { cx } from "../../../styles/cx";
import { InlineOverflow } from "../../../styles/inline-overflow";
import styles from "./fact-list.module.css";

export interface Fact {
  label: string;
  value: ReactNode;
  detail?: ReactNode;
  figure?: ReactNode;
  desktopOnly?: boolean;
}

export interface FactListProps {
  facts: readonly Fact[];
  phone?: boolean;
  variant?:
    | "rows"
    | "columns"
    | "cover"
    | "detail"
    | "record"
    | "participant"
    | "credential";
  valueStyle?: "plain";
  className?: string;
}

export function FactList({
  facts,
  phone,
  variant = "rows",
  valueStyle,
  className,
}: FactListProps) {
  return (
    <dl
      className={cx(styles.facts, className)}
      data-phone={phone || undefined}
      data-variant={variant}
      data-value-style={valueStyle}
    >
      {facts
        .filter(({ desktopOnly }) => !phone || !desktopOnly)
        .map(({ label, value, detail, figure }) => (
          <div
            key={label}
            className={styles.fact}
            data-figure={figure != null || undefined}
          >
            <InlineOverflow as="dt">{label}</InlineOverflow>
            <dd>
              <InlineOverflow as="span" className={styles.value}>
                {valueStyle === "plain" ? (
                  <span>{value}</span>
                ) : (
                  <strong>{value}</strong>
                )}
                {detail && <small>{detail}</small>}
              </InlineOverflow>
              {figure}
            </dd>
          </div>
        ))}
    </dl>
  );
}

/** A decorative share from 0 to 1, paired with the fact's visible reading. */
export function FactMeter({ share }: { share: number }) {
  return (
    <Meter presentation="compact" value={share} max={1} aria-hidden="true">
      <MeterTrack>
        <MeterIndicator />
      </MeterTrack>
    </Meter>
  );
}
