import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { FactList, type Fact } from "../../shared/fact-list";
import { coverColors, type CoverHue } from "../cover";
import styles from "./cover-numbers.module.css";

export function DailyReadsChart({
  days,
  startLabel,
  endLabel,
}: {
  days: readonly (readonly { hue: CoverHue; count: number }[])[];
  startLabel?: string;
  endLabel: string;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const totals = days.map((day) =>
    day.reduce((sum, segment) => sum + segment.count, 0),
  );
  const total = totals.reduce((sum, count) => sum + count, 0);
  const peak = Math.max(0, ...totals);
  if (!peak) return null;
  return (
    <figure className={styles.daily}>
      <figcaption>
        {t("ui.knowledge.coverNumbers.readsTotal", {
          number: total,
          count: number(total),
        })}
      </figcaption>
      <div
        className={styles.dailyPlot}
        role="img"
        aria-label={t("ui.knowledge.coverNumbers.dailySummary", {
          count: number(total),
          peak: number(peak),
        })}
      >
        {days.map((day, index) => (
          <div key={index} aria-hidden="true">
            {day.map(
              ({ hue, count }, segment) =>
                count > 0 && (
                  <i
                    key={segment}
                    className={coverColors(hue)}
                    style={{ blockSize: `${String((count / peak) * 100)}%` }}
                  />
                ),
            )}
          </div>
        ))}
      </div>
      <div className={styles.dailyRange}>
        <span>{startLabel}</span>
        <span>{endLabel}</span>
      </div>
    </figure>
  );
}

export function DailyBars({
  counts,
  variant,
}: {
  counts: readonly number[];
  variant: "cover" | "phone" | "byline";
}) {
  const max = Math.max(1, ...counts);
  return (
    <span className={styles.bars} data-variant={variant} aria-hidden="true">
      {counts.map((value, index) => (
        <i
          key={index}
          style={{ blockSize: `max(2px, ${String((value / max) * 100)}%)` }}
          data-last={index === counts.length - 1 || undefined}
        />
      ))}
    </span>
  );
}

export interface CoverNumbersProps {
  entries: number;
  fresh?: number;
  daily?: readonly number[];
  phone?: boolean;
}

export function CoverNumbers({
  entries,
  fresh,
  daily,
  phone,
}: CoverNumbersProps) {
  const t = useTranslations();
  const formats = useFormats();
  const facts: Fact[] = [
    {
      label: t("ui.knowledge.coverNumbers.entries"),
      value: formats.number(entries),
    },
  ];
  if (fresh) {
    facts.push({
      label: t("ui.knowledge.coverNumbers.new"),
      value: formats.number(fresh),
    });
  }
  if (daily) {
    facts.push({
      label: phone
        ? t("ui.knowledge.coverNumbers.agentReads")
        : t("ui.knowledge.coverNumbers.agentReads14Days"),
      value: formats.number(daily.reduce((total, count) => total + count, 0)),
      figure: <DailyBars counts={daily} variant={phone ? "phone" : "cover"} />,
    });
  }
  return <FactList facts={facts} phone={phone} variant="cover" />;
}
