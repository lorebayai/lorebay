"use client";

import { Meter, MeterIndicator, MeterTrack } from "@lorebay/ui/meter";
import { Spinner } from "@lorebay/ui/spinner";

import css from "./export-progress.module.css";

export function ExportProgressMeter({
  done,
  total,
  label,
  meterLabel,
  variant = "row",
}: {
  done?: number;
  total?: number;
  label: string;
  meterLabel: string;
  variant?: "row" | "sheet";
}) {
  const counted = total !== undefined && total > 0 && done !== undefined;
  const current = counted ? Math.min(Math.max(done, 0), total) : 0;
  const showStatus = !(variant === "sheet" && counted);
  return (
    <div className={css.exportProgress} data-variant={variant}>
      {showStatus && (
        <span className={css.exportStatus}>
          {!counted && <Spinner aria-hidden="true" />}
          <span>{label}</span>
        </span>
      )}
      {counted && (
        <Meter
          value={current}
          min={0}
          max={total}
          presentation={variant === "sheet" ? "default" : "compact"}
          aria-label={meterLabel}
          className={css.exportMeter}
        >
          <MeterTrack>
            <MeterIndicator />
          </MeterTrack>
        </Meter>
      )}
    </div>
  );
}
