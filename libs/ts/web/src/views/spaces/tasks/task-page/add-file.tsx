"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FileUploadRow } from "@lorebay/ui/file-upload";
import { MenuItem } from "@lorebay/ui/menu";
import type { Translate } from "@lorebay/ui/messages";
import { useEffect, useState, type ReactNode } from "react";
import { UPLOAD_PART_BYTES } from "../../../../api/files";
import { refusalText } from "../../../../shell/action-result";
import { fileNameKind, previewsAsImage } from "./files-model";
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

export type UploadPhase =
  "chosen" | "queued" | "sending" | "refused" | "failed" | "sent";

export interface InlineUploadState {
  phase: UploadPhase;
  received: number;
  status?: number;
  code?: string;
  detail?: string;
  messageKey?: Parameters<Translate>[0];
}

export function isTooBigUpload(row: { status?: number; code?: string }) {
  return (
    row.status === 413 ||
    row.code === "file.too_large" ||
    row.code === "validation.payload_too_large" ||
    row.code === "http_413"
  );
}

export function emptyFilesLabel(t: Translate) {
  return t("web.taskFiles.empty");
}

export function uploadError(
  t: Translate,
  row: {
    phase: UploadPhase;
    status?: number;
    code?: string;
    detail?: string;
    messageKey?: Parameters<Translate>[0];
  },
  tooBig = isTooBigUpload(row),
) {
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

function useFilePreviewUrl(file: File | undefined) {
  const [preview, setPreview] = useState<{ file: File; url: string }>();
  useEffect(() => {
    if (!file || !previewsAsImage(file.name)) return;
    const url = URL.createObjectURL(file);
    const candidate = new Image();
    candidate.src = url;
    let active = true;
    void candidate.decode().then(
      () => {
        if (active) setPreview({ file, url });
      },
      () => {
        if (active) URL.revokeObjectURL(url);
      },
    );
    return () => {
      active = false;
      URL.revokeObjectURL(url);
    };
  }, [file]);
  return file && preview?.file === file ? preview.url : undefined;
}

export function InlineUploadRow({
  file,
  state,
  phone,
  onRetry,
  onDismiss,
}: {
  file: File;
  state?: InlineUploadState;
  phone: boolean;
  onRetry?: () => void;
  onDismiss?: (row: HTMLLIElement) => void;
}) {
  const t = useTranslations();
  const previewUrl = useFilePreviewUrl(file);
  const current: InlineUploadState = state ?? {
    phase: "chosen",
    received: 0,
  };
  const name = isolate(file.name);
  const tooBig = isTooBigUpload(current);
  const statusLabel =
    current.phase === "queued"
      ? t("web.taskFiles.waiting")
      : current.phase === "sending"
        ? t("web.taskFiles.sending")
        : current.phase === "sent"
          ? justAddedLabel(t)
          : undefined;
  return (
    <FileUploadRow
      name={file.name}
      previewSrc={previewUrl}
      size={file.size}
      kind={fileNameKind(file.name)}
      phase={current.phase}
      received={current.received}
      indeterminate={file.size <= UPLOAD_PART_BYTES}
      progressLabel={t("web.taskFiles.sendingProgress", { name })}
      statusLabel={statusLabel}
      message={uploadError(t, current, tooBig)}
      retryLabel={t("web.taskFiles.sendAgain")}
      retryAriaLabel={t("web.taskFiles.sendAgainFile", { name })}
      removeLabel={t("web.taskFiles.remove")}
      removeAriaLabel={t("web.taskFiles.removeFile", { name })}
      refreshLabel={t("web.taskFiles.refresh")}
      refreshAriaLabel={t("web.taskFiles.refreshFile", { name })}
      moreLabel={t("web.taskFiles.moreActions", { name })}
      phone={phone}
      onRetry={
        onRetry && current.phase === "failed" && current.code !== "missing_file"
          ? onRetry
          : undefined
      }
      onDismiss={onDismiss}
    />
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
    const tooBig = isTooBigUpload(row);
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
