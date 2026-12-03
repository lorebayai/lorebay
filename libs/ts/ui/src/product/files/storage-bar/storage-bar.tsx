import { MeterGauge, type MeterSegment } from "../../../primitives/meter";
import { cx } from "../../../styles/cx";
import styles from "./storage-bar.module.css";

export type StoragePartId = "current" | "versions" | "evidence" | "other";

export interface StoragePart {
  id: StoragePartId;
  label: string;
  gb: number;
}

export interface StorageBarProps {
  usedGb: number;
  /** The server's limit where it shows limits; undefined marks nothing. */
  limitGb?: number;
  parts?: readonly StoragePart[];
  /** A formatted age such as "2 min". */
  updated?: string;
  stale?: boolean;
  consequence?: boolean;
  name?: string;
  className?: string;
}

export const storageLimitConsequence =
  "At the limit, agents can't store new files. Links still work, and everything stays viewable.";

const gigabytes = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });
const partOrder: readonly StoragePartId[] = [
  "current",
  "versions",
  "evidence",
  "other",
];

function formatGb(value: number) {
  return `${gigabytes.format(value)} GB`;
}

export function StorageBar({
  usedGb,
  limitGb,
  parts,
  updated,
  stale = false,
  consequence = true,
  name = "Storage",
  className,
}: StorageBarProps) {
  const usage = formatGb(usedGb);
  const empty = usedGb === 0;
  const end =
    limitGb === undefined ? null : `New files stop at ${formatGb(limitGb)}`;
  const pastLimit = limitGb !== undefined && usedGb > limitGb;
  const context = pastLimit
    ? `${formatGb(usedGb - limitGb)} past the limit`
    : undefined;
  const emptyLabel = empty && limitGb !== undefined;
  const valueText = [
    emptyLabel ? "Nothing stored yet" : `${usage} stored`,
    context,
    end,
  ]
    .filter(Boolean)
    .join(", ");

  const sortedParts = parts?.toSorted(
    (a, b) => partOrder.indexOf(a.id) - partOrder.indexOf(b.id),
  );
  const segments: MeterSegment[] | undefined = sortedParts?.map(
    ({ gb, label }) => ({ value: gb, label }),
  );

  return (
    <div className={cx(styles.root, className)}>
      <MeterGauge
        name={name}
        value={usedGb}
        max={limitGb ?? (empty ? 1 : usedGb)}
        formatValue={formatGb}
        label={
          <span className={styles.reading} data-empty={empty || undefined}>
            {emptyLabel ? (
              "Nothing stored yet"
            ) : (
              <>
                <strong>{usage}</strong> {"stored"}
                {context && (
                  <>
                    {" · "}
                    <span className={styles.context}>{context}</span>
                  </>
                )}
              </>
            )}
          </span>
        }
        valueText={valueText}
        end={end}
        segments={segments}
        segmentLabels={Boolean(parts)}
        usedLabel="Stored"
        restLabel="Room before new files stop"
        overLabel="Held past the limit"
        draft={empty}
        stale={stale}
      />
      {pastLimit && !!sortedParts?.length && (
        <ul
          className={styles.breakdown}
          aria-label="Storage breakdown"
          role="list"
        >
          {sortedParts.map(({ id, label, gb }) => (
            <li key={id}>
              {label}: <strong>{formatGb(gb)}</strong>
            </li>
          ))}
        </ul>
      )}
      {consequence && limitGb !== undefined && usedGb >= 0.8 * limitGb && (
        <p className={styles.consequence}>{storageLimitConsequence}</p>
      )}
      {updated && <p className={styles.age}>Figures updated {updated} ago</p>}
    </div>
  );
}
