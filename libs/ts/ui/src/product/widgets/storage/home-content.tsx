"use client";

import {
  Meter,
  MeterIndicator,
  MeterLabel,
  MeterTrack,
} from "../../../primitives/meter";
import type { StoragePart } from "../../files/storage-bar";
import { Empty, Rows, type WidgetContentProps } from "../widget-content";
import type { StorageUsage } from "./storage";
import css from "./storage.module.css";

type Props = Pick<WidgetContentProps, "size" | "phone" | "preview"> & {
  usage?: StorageUsage;
  parts?: readonly StoragePart[];
};

export function HomeStorage({ usage, parts, size, phone, preview }: Props) {
  if (!usage)
    return (
      <Empty
        name="Storage"
        message="Files use this space’s storage as they’re added."
      />
    );
  const { usedGb, limitGb } = usage;
  const reading = (
    <>
      <strong>{usedGb} GB</strong> stored
    </>
  );

  return (
    <>
      {limitGb === undefined ? (
        <p>{reading}</p>
      ) : (
        <Meter
          className={css.storageMeter}
          max={limitGb}
          value={usedGb}
          getValueLabel={() =>
            `${String(usedGb)} GB stored of ${limitGb.toLocaleString("en-US")} GB`
          }
        >
          <MeterLabel>{reading}</MeterLabel>
          <MeterTrack className={css.storageTrack}>
            <MeterIndicator />
          </MeterTrack>
          <span className={css.storageNote}>
            New files stop at {limitGb.toLocaleString("en-US")} GB
          </span>
        </Meter>
      )}
      {!phone && !preview && size !== "S" && parts && (
        <Rows
          rows={parts.map(({ id, label, gb }) => ({
            id,
            title: label,
            mark: `${String(gb)} GB`,
          }))}
        />
      )}
    </>
  );
}
