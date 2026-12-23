"use client";

import { useLocale } from "#translator";
import {
  StorageBar,
  formatStorage,
  isNearStorageLimit,
  type StoragePart,
} from "../../files/storage-bar";
import {
  Empty,
  Rows,
  sizeLimit,
  type WidgetContentProps,
} from "../widget-content";
import type { StorageUsage } from "./storage";

type Props = Pick<WidgetContentProps, "size" | "phone" | "preview"> & {
  usage?: StorageUsage;
  parts?: readonly StoragePart[];
};

/** Keeps the largest parts, and other spaces last, and sums the rest, so the rows still add up. */
function largestParts(parts: readonly StoragePart[], limit: number) {
  if (parts.length <= limit) return parts;
  const other = parts.filter(({ id }) => id === "other");
  const own = parts
    .filter(({ id }) => id !== "other")
    .toSorted((a, b) => b.gb - a.gb);
  const rest = own.splice(limit - other.length - 1);
  return [
    ...own,
    {
      id: "rest",
      label: `${String(rest.length)} more`,
      gb: rest.reduce((sum, { gb }) => sum + gb, 0),
    },
    ...other,
  ];
}

export function HomeStorage({ usage, parts, size, phone, preview }: Props) {
  const locale = useLocale();
  if (!usage)
    return (
      <Empty
        name="Storage"
        message="Files use this space’s storage as they’re added."
      />
    );
  const { usedGb, limitGb } = usage;
  const shown =
    parts && largestParts(parts, sizeLimit[phone || size === "S" ? "M" : size]);
  const detailed =
    !phone && !preview && (size !== "S" || isNearStorageLimit(usedGb, limitGb));
  const showRows = detailed && usedGb > 0 && !!shown?.length;
  return (
    <>
      <StorageBar
        usedGb={usedGb}
        limitGb={limitGb}
        parts={preview ? undefined : shown}
        partNames={!showRows}
        consequence={!preview}
      />
      {showRows && (
        <Rows
          rows={shown.map(({ id, label, gb }) => ({
            id,
            title: label,
            mark: formatStorage(locale, gb, limitGb),
          }))}
        />
      )}
    </>
  );
}
