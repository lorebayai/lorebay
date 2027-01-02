"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FileUploadRow } from "@lorebay/ui/file-upload";
import { MenuItem } from "@lorebay/ui/menu";
import type { Translate } from "@lorebay/ui/messages";
import type { ReactNode } from "react";
import { UPLOAD_PART_BYTES } from "../../../../api/files";
import { refusalText } from "../../../../shell/action-result";
import { fileNameKind } from "./files-model";
import css from "./add-file.module.css";

export interface TaskUploadRowData {
  key: string;
  name: string;
  assignedName?: string;
  previewUrl?: string;
  size: number;
  phase: "queued" | "sending" | "refused" | "failed" | "sent";
  received: number;
  fileId?: string;
  store?: {
    namespaceId: string;
    spaceId: string;
    fileId: string;
    storeId: string;
  };
  status?: number;
  code?: string;
  detail?: string;
  messageKey?: Parameters<Translate>[0];
}

export interface TaskFileAdding {
  onChoose?: () => void;
  onDrop?: (files: File[]) => void;
  rows: readonly TaskUploadRowData[];
  justAddedIds?: ReadonlySet<string>;
  onOpenRefused?: (row: TaskUploadRowData) => void;
  onRetry?: (key: string) => void;
  onDismiss: (key: string) => void;
  onRefresh?: () => void;
}

export function isolate(name: string): string {
  return `\u2068${name}\u2069`;
}

export function AddFileButton({
  phone,
  onChoose,
}: {
  phone: boolean;
  onChoose: () => void;
}) {
  const t = useTranslations();
  return (
    <Button
      variant={phone ? "primary" : "secondary"}
      size={phone ? "touch" : "md"}
      data-add-file=""
      onClick={onChoose}
    >
      {t("web.taskFiles.add")}
    </Button>
  );
}

export function AddFileMenuItem({ onChoose }: { onChoose: () => void }) {
  const t = useTranslations();
  return <MenuItem onSelect={onChoose}>{t("web.taskFiles.add")}</MenuItem>;
}

export function AddFileHeaderRow({
  heading,
  phone,
  onChoose,
}: {
  heading?: ReactNode;
  phone: boolean;
  onChoose?: () => void;
}) {
  if (!heading && !onChoose) return null;
  return (
    <div className={css.headerRow}>
      {heading ? <h2 className={css.heading}>{heading}</h2> : <span />}
      {onChoose && <AddFileButton phone={phone} onChoose={onChoose} />}
    </div>
  );
}

export function AddFileDropArea({ onChoose }: { onChoose: () => void }) {
  const t = useTranslations();
  return (
    <div className={css.emptyDrop}>
      <button
        type="button"
        className={css.emptyDropButton}
        data-add-file=""
        onClick={onChoose}
      >
        {t("web.taskFiles.dropEmpty")}
      </button>
    </div>
  );
}

export function justAddedLabel(t: Translate) {
  return t("web.taskFiles.justAdded");
}

function uploadError(t: Translate, row: TaskUploadRowData, tooBig: boolean) {
  if (row.phase === "failed") {
    if (row.code === "network") return t("web.taskFiles.noConnection");
    if (row.code === "report.unknown") return t("web.taskFiles.reportUnknown");
    if (row.code === "missing_file") return t("web.taskFiles.sendFailed");
    return refusalText(t, row) ?? t("web.taskFiles.sendFailed");
  }
  if (row.phase !== "refused") return undefined;
  if (tooBig) return t("web.taskFiles.tooBig");
  if (row.status === 403) return t("web.taskFiles.notAllowed");
  return (
    refusalText(t, row) ??
    t("web.taskFiles.refusedFallback", { brand: t("brand") })
  );
}

export function UploadRowItems({
  adding,
  phone,
  onDismiss,
}: {
  adding: TaskFileAdding;
  phone: boolean;
  onDismiss: (key: string, row: HTMLElement) => void;
}) {
  const t = useTranslations();
  return adding.rows.map((row) => {
    const name = isolate(row.name);
    const renamed =
      row.assignedName !== undefined && row.assignedName !== row.name;
    const tooBig =
      row.status === 413 ||
      row.code === "file.too_large" ||
      row.code === "validation.payload_too_large" ||
      row.code === "http_413";
    const statusLabel =
      row.phase === "queued"
        ? t("web.taskFiles.waiting")
        : row.phase === "sending"
          ? t("web.taskFiles.sending")
          : row.phase === "sent"
            ? renamed
              ? t("web.taskFiles.renamed", {
                  original: name,
                  name: isolate(row.assignedName ?? row.name),
                })
              : justAddedLabel(t)
            : undefined;
    return (
      <FileUploadRow
        key={row.key}
        name={row.name}
        previewSrc={row.previewUrl}
        size={row.size}
        kind={fileNameKind(row.name)}
        phase={row.phase}
        received={row.received}
        indeterminate={row.size <= UPLOAD_PART_BYTES}
        progressLabel={t("web.taskFiles.sendingProgress", { name })}
        statusLabel={statusLabel}
        message={uploadError(t, row, tooBig)}
        retryLabel={t("web.taskFiles.sendAgain")}
        retryAriaLabel={t("web.taskFiles.sendAgainFile", { name })}
        removeLabel={t("web.taskFiles.remove")}
        removeAriaLabel={t("web.taskFiles.removeFile", { name })}
        refreshLabel={t("web.taskFiles.refresh")}
        refreshAriaLabel={t("web.taskFiles.refreshFile", { name })}
        moreLabel={t("web.taskFiles.moreActions", { name })}
        phone={phone}
        onRetry={
          adding.onRetry && row.code !== "missing_file"
            ? () => adding.onRetry?.(row.key)
            : undefined
        }
        onDismiss={(element) => {
          onDismiss(row.key, element);
        }}
        onRefresh={renamed ? undefined : adding.onRefresh}
        onOpenRefused={
          adding.onOpenRefused && (tooBig || row.code === "file.secret_found")
            ? () => adding.onOpenRefused?.(row)
            : undefined
        }
      />
    );
  });
}
