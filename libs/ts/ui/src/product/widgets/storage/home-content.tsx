"use client";

import { useLocale, useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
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
import { StorageTrimAction, type StorageTrimControls } from "./trim";

type Props = Pick<WidgetContentProps, "size" | "phone" | "preview"> & {
  usage?: StorageUsage;
  parts?: readonly StoragePart[];
  trim?: StorageTrimControls;
};

export function storageParts(
  t: Translate,
  amounts: {
    current: number;
    older: number;
    evidence: number;
    other?: number;
  },
): StoragePart[] {
  return [
    {
      id: "current",
      gb: amounts.current,
      label: t("ui.fileWidgets.storage.trim.current"),
    },
    {
      id: "versions",
      gb: amounts.older,
      label: t("ui.fileWidgets.storage.trim.olderPart"),
    },
    {
      id: "evidence",
      gb: amounts.evidence,
      label: t("ui.fileWidgets.storage.trim.evidence"),
    },
    ...(amounts.other === undefined
      ? []
      : [
          {
            id: "other",
            gb: amounts.other,
            label: t("ui.fileWidgets.storage.trim.other"),
          },
        ]),
  ];
}

/** Keeps the largest parts, and other spaces last, and sums the rest, so the rows still add up. */
function largestParts(
  parts: readonly StoragePart[],
  limit: number,
  t: Translate,
) {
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
      label: t("ui.fileWidgets.storage.moreParts", { count: rest.length }),
      gb: rest.reduce((sum, { gb }) => sum + gb, 0),
    },
    ...other,
  ];
}

export function HomeStorage({
  usage,
  parts,
  size,
  phone,
  preview,
  trim,
}: Props) {
  const t = useTranslations();
  const locale = useLocale();
  if (!usage)
    return (
      <Empty
        name={t("ui.fileWidgets.storage.title")}
        message={t("ui.fileWidgets.storage.homeEmpty")}
      />
    );
  const { usedGb, limitGb } = usage;
  const shown =
    parts &&
    largestParts(parts, sizeLimit[phone || size === "S" ? "M" : size], t);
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
      {!preview && trim && <StorageTrimAction {...trim} phone={phone} />}
    </>
  );
}
