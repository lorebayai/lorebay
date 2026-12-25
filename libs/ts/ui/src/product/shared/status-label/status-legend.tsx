"use client";

import { useTranslations } from "#translator";
import { Toggle } from "@ui-sdk/react/toggle";
import { useFormats } from "../../../format";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import {
  resolveStatusLabel,
  StatusLabel,
  type StatusLabelValue,
} from "./status-label";
import styles from "./status-legend.module.css";

export type StatusLegendItem = {
  id: string;
  label: StatusLabelValue;
  count: number;
};

export type StatusLegendProps = {
  label: string;
  items: readonly StatusLegendItem[];
  total: { label: string; count: number };
  value: string | null;
  onValueChange: (value: string | null) => void;
};

export function StatusLegend({
  label,
  items,
  total,
  value,
  onValueChange,
}: StatusLegendProps) {
  const selected = items.find((item) => item.id === value);
  const t = useTranslations();
  const formats = useFormats();
  const display = selected && resolveStatusLabel(t, selected.label);

  return (
    <>
      <div className={styles.legend} role="group" aria-label={label}>
        {items.map((item) => (
          <Toggle
            key={item.id}
            className={styles.filter}
            pressed={selected === item}
            onPressedChange={(pressed) => {
              onValueChange(pressed ? item.id : null);
            }}
          >
            <StatusLabel className={styles.filterLabel} {...item.label} />
            <span className={styles.count} data-zero={item.count === 0}>
              {formats.number(item.count)}
            </span>
          </Toggle>
        ))}
      </div>
      <div className={styles.total}>
        <span>{total.label}</span>
        <span className={styles.count}>{formats.number(total.count)}</span>
      </div>
      <VisuallyHidden role="status">
        {display
          ? t("ui.shared.statusLegend.filteredTo", { label: display.label })
          : t("ui.shared.statusLegend.cleared")}
      </VisuallyHidden>
    </>
  );
}
