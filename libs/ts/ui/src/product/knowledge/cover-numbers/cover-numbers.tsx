import { FactList, type Fact } from "../../shared/fact-list";
import styles from "./cover-numbers.module.css";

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
  const facts: Fact[] = [{ label: "Entries", value: entries }];
  if (fresh) facts.push({ label: "New", value: fresh });
  if (daily) {
    facts.push({
      label: phone ? "Agent reads" : "Agent reads, 14 days",
      value: daily
        .reduce((total, count) => total + count, 0)
        .toLocaleString("en-US"),
      figure: <DailyBars counts={daily} variant={phone ? "phone" : "cover"} />,
    });
  }
  return <FactList facts={facts} phone={phone} variant="cover" />;
}
