import type { Translate } from "../../../../messages";
import { useLocale, useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { MeterGauge, type MeterSegment } from "../../../primitives/meter";
import { cx } from "../../../styles/cx";
import { formatStorage, storageShare } from "./storage-amount";
import styles from "./storage-bar.module.css";

export interface StoragePart {
  /** "current", "versions", "evidence" or "other", or a goal's ID where a split by goal is shown. */
  id: string;
  label: string;
  gb: number;
}

export interface StorageBarProps {
  usedGb: number;
  /** The server's limit where it shows limits; undefined marks nothing. */
  limitGb?: number;
  parts?: readonly StoragePart[];
  /** Set false where the caller names each part and its amount below. */
  partNames?: boolean;
  /** A formatted age such as "2 min". */
  updated?: string;
  stale?: boolean;
  consequence?: boolean;
  name?: string;
  className?: string;
}

export function storageLimitConsequence(t: Translate) {
  return t("ui.compositions.storage.limitConsequence");
}

const partOrder = ["current", "versions", "evidence", "other"];

export function isNearStorageLimit(usedGb: number, limitGb?: number) {
  // Decimal amounts can round an exact 80% slightly below 0.8.
  return limitGb !== undefined && usedGb >= limitGb * (0.8 - Number.EPSILON);
}

export function StorageBar({
  usedGb,
  limitGb,
  parts,
  partNames = true,
  updated,
  stale = false,
  consequence = true,
  name,
  className,
}: StorageBarProps) {
  const t = useTranslations();
  const locale = useLocale();
  const formatNumbers = useFormats();
  const format = (gb: number) => formatStorage(locale, gb, limitGb);
  const usage = format(usedGb);
  const empty = usedGb <= 0;
  const end =
    limitGb === undefined
      ? undefined
      : t("ui.compositions.storageBar.end", {
          limit: formatStorage(locale, limitGb),
        });
  const context =
    limitGb !== undefined && usedGb > limitGb
      ? t("ui.compositions.storageBar.overLimit", {
          amount: formatStorage(locale, usedGb - limitGb),
        })
      : undefined;
  const reading = empty
    ? t("ui.compositions.storageBar.empty")
    : t("ui.compositions.storageBar.stored", { usage });
  const segments: MeterSegment[] | undefined = parts
    ?.toSorted((a, b) => partOrder.indexOf(a.id) - partOrder.indexOf(b.id))
    .map(({ gb, label }) => ({
      value: gb,
      label,
      detail: `${format(gb)} · ${storageShare(t, gb, usedGb)}`,
    }));
  const label = (
    <span className={styles.reading} data-empty={empty || undefined}>
      {empty
        ? reading
        : t.rich("ui.compositions.storageBar.storedRich", {
            usage,
            strong: (chunks) => <strong>{chunks}</strong>,
          })}
    </span>
  );
  // With no limit and no parts, a bar has nothing to measure and would read as full.
  const measured = limitGb !== undefined || empty || !!segments?.length;

  return (
    <div className={cx(styles.root, className)}>
      {measured ? (
        <MeterGauge
          name={name ?? t("ui.compositions.storageBar.name")}
          value={usedGb}
          max={limitGb ?? (empty ? 1 : usedGb)}
          formatValue={format}
          label={label}
          context={context}
          valueText={formatNumbers.list(
            [reading, context, end].filter((part): part is string =>
              Boolean(part),
            ),
            "comma",
          )}
          end={end}
          segments={segments}
          segmentLabels={partNames}
          keepLabelCase={parts?.some(({ id }) => !partOrder.includes(id))}
          usedLabel={t("ui.compositions.storageBar.usedLabel")}
          restLabel={t("ui.compositions.storageBar.restLabel")}
          overLabel={t("ui.compositions.storageBar.overLabel")}
          draft={empty}
          stale={stale}
        />
      ) : (
        <p className={styles.amount}>{label}</p>
      )}
      {consequence && isNearStorageLimit(usedGb, limitGb) && (
        <p className={styles.consequence}>{storageLimitConsequence(t)}</p>
      )}
      {updated && (
        <p className={styles.age}>
          {t("ui.compositions.storageBar.updated", { updated })}
        </p>
      )}
    </div>
  );
}
