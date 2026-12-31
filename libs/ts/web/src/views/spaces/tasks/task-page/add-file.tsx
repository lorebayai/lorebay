"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FileUploadRow } from "@lorebay/ui/file-upload";
import type { Translate } from "@lorebay/ui/messages";
import { Upload } from "lucide-react";
import type { ReactNode } from "react";
import { UPLOAD_PART_BYTES } from "../../../../api/files";
import { refusalText } from "../../../../shell/action-result";
import { fileNameKind } from "./files-model";
import css from "./add-file.module.css";

export interface TaskUploadRowData {
  key: string;
  name: string;
  assignedName?: string;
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
  onRetry?: (key: string) => void;
  onDismiss: (key: string) => void;
  onRefresh?: () => void;
}

function isolate(name: string): string {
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
      variant="secondary"
      size={phone ? "touch" : "sm"}
      leadingIcon={Upload}
      onClick={onChoose}
    >
      {t("web.taskFiles.add")}
    </Button>
  );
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
      <button type="button" className={css.emptyDropButton} onClick={onChoose}>
        {t("web.taskFiles.dropEmpty")}
      </button>
    </div>
  );
}

export function UploadRows({
  adding,
  phone,
}: {
  adding: TaskFileAdding;
  phone: boolean;
}) {
  const t = useTranslations();
  if (!adding.rows.length) return null;
  const brand = t("brand");
  const dismissLabel = t("web.taskFiles.dismiss");
  const refreshLabel = t("web.taskFiles.refresh");

  return (
    <ul className={css.rows} aria-label={t("web.taskFiles.uploadListLabel")}>
      {adding.rows.map((row) => {
        const displayName = row.assignedName ?? row.name;
        const isolated = isolate(displayName);
        const renamed = displayName !== row.name;
        const progressLabel = t("web.taskFiles.sendingProgress", {
          name: isolated,
        });
        const message =
          row.phase === "failed"
            ? row.code === "network"
              ? t("web.taskFiles.noConnection")
              : row.code === "report.unknown"
                ? t("web.taskFiles.reportUnknown")
                : (refusalText(t, row) ?? t("web.taskFiles.sendFailed"))
            : row.phase === "refused"
              ? row.status === 413 ||
                row.code === "file.too_large" ||
                row.code === "validation.payload_too_large" ||
                row.code === "http_413"
                ? t("web.taskFiles.tooBig")
                : row.status === 403
                  ? t("web.taskFiles.notAllowed")
                  : (refusalText(t, row) ??
                    t("web.taskFiles.refusedFallback", { brand }))
              : undefined;
        const statusLabel =
          row.phase === "sent" && renamed
            ? t("web.taskFiles.renamed", {
                original: isolate(row.name),
                name: isolated,
              })
            : undefined;
        return (
          <FileUploadRow
            key={row.key}
            name={displayName}
            size={row.size}
            kind={fileNameKind(displayName)}
            phase={row.phase}
            received={row.received}
            indeterminate={row.size <= UPLOAD_PART_BYTES}
            progressLabel={progressLabel}
            statusLabel={statusLabel}
            message={message}
            retryLabel={
              row.code === "network"
                ? t("web.taskFiles.sendAgain")
                : t("web.taskFiles.tryAgain")
            }
            dismissLabel={dismissLabel}
            refreshLabel={refreshLabel}
            phone={phone}
            onRetry={
              adding.onRetry &&
              row.phase === "failed" &&
              row.code !== "missing_file"
                ? () => {
                    adding.onRetry?.(row.key);
                  }
                : undefined
            }
            onDismiss={() => {
              adding.onDismiss(row.key);
            }}
            onRefresh={renamed ? undefined : adding.onRefresh}
          />
        );
      })}
    </ul>
  );
}
