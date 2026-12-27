import type { ReactNode } from "react";
import { Meter, MeterIndicator, MeterTrack } from "../../../primitives/meter";
import { cx } from "../../../styles/cx";
import { InlineOverflow } from "../../../styles/inline-overflow";
import styles from "./fact-list.module.css";

export interface Fact {
  /** Set when facts share a label. */
  id?: string;
  label: string;
  value: ReactNode;
  detail?: ReactNode;
  /** Keeps the detail where the list is too narrow to show the others'. */
  keepDetail?: boolean;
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
    | "credential"
    | "sheet";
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
        .map(({ id, label, value, detail, keepDetail, figure }) => (
          <div
            key={id ?? label}
            className={styles.fact}
            data-figure={figure != null || undefined}
          >
            <InlineOverflow as="dt">{label}</InlineOverflow>
            <dd>
              <InlineOverflow as="span" className={styles.value}>
                {valueStyle === "plain" ? (
                  <span>
                    <bdi>{value}</bdi>
                  </span>
                ) : (
                  <strong>
                    <bdi>{value}</bdi>
                  </strong>
                )}
                {detail && (
                  <small data-keep={keepDetail || undefined}>
                    <bdi>{detail}</bdi>
                  </small>
                )}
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
