"use client";

import {
  FileInput as UiFileInput,
  FileInputDropzone as UiFileInputDropzone,
} from "@ui-sdk/react/file-input";
import { X } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { cx } from "../../../styles/cx";
import { FileThumbnail, type FileKind } from "../file-thumbnail";
import css from "./file-upload.module.css";

export interface FileDropProps {
  disabled?: boolean;
  className?: string;
  onDrop: (files: File[]) => void;
  children: ReactNode;
}

export function FileDrop({
  disabled = false,
  className,
  onDrop,
  children,
}: FileDropProps) {
  if (disabled) return <div className={className}>{children}</div>;
  return (
    <UiFileInput
      multiple
      value={[]}
      announcement={() => null}
      className={css.dropRoot}
      onValueChange={(files, details) => {
        details.cancel();
        if (files.length) onDrop(files);
      }}
    >
      {() => (
        <UiFileInputDropzone className={cx(css.dropzone, className)}>
          {({ dragging }) => (
            <div
              className={css.dropInner}
              data-dragging={dragging || undefined}
            >
              {children}
            </div>
          )}
        </UiFileInputDropzone>
      )}
    </UiFileInput>
  );
}

export interface FileUploadRowProps {
  name: string;
  size: number;
  kind?: FileKind;
  phase: "queued" | "sending" | "refused" | "failed" | "sent";
  received: number;
  indeterminate?: boolean;
  progressLabel: string;
  statusLabel?: string;
  message?: string;
  retryLabel?: string;
  dismissLabel: string;
  refreshLabel?: string;
  phone?: boolean;
  onRetry?: () => void;
  onDismiss?: () => void;
  onRefresh?: () => void;
}

export function FileUploadRow({
  name,
  size,
  kind = "document",
  phase,
  received,
  indeterminate = false,
  progressLabel,
  statusLabel,
  message,
  retryLabel,
  dismissLabel,
  refreshLabel,
  phone = false,
  onRetry,
  onDismiss,
  onRefresh,
}: FileUploadRowProps) {
  const active = phase === "queued" || phase === "sending";
  const animated = phase === "sending" && indeterminate;
  const fraction = size > 0 ? Math.min(1, Math.max(0, received / size)) : 0;
  const percent = Math.round(fraction * 100);
  const buttonSize = phone ? "touch" : "sm";
  const reason = phase === "sent" ? statusLabel : message;
  const error = phase === "refused" || phase === "failed";

  return (
    <li className={css.row} data-phase={phase} data-phone={phone || undefined}>
      <span className={css.glyph} aria-hidden="true">
        <FileThumbnail preview={{ kind: "cover", file: { kind } }} size="xs" />
      </span>
      <span className={css.nameWrap}>
        <bdi className={css.name} dir="auto" title={name}>
          {name}
        </bdi>
      </span>
      {reason && (
        <span
          className={error ? css.error : css.status}
          role={error ? "alert" : "status"}
        >
          {reason}
        </span>
      )}
      <div className={css.actions}>
        {phase === "failed" && onRetry && retryLabel && (
          <Button variant="secondary" size={buttonSize} onClick={onRetry}>
            {retryLabel}
          </Button>
        )}
        {phase === "sent" && onRefresh && refreshLabel && (
          <Button variant="ghost" size={buttonSize} onClick={onRefresh}>
            {refreshLabel}
          </Button>
        )}
        {!active &&
          onDismiss &&
          !(phase === "failed" && onRetry && retryLabel) && (
            <IconButton
              icon={X}
              size={buttonSize}
              label={dismissLabel}
              onClick={onDismiss}
            />
          )}
      </div>
      {active && (
        <div
          className={css.track}
          role="progressbar"
          aria-label={progressLabel}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={
            animated ? undefined : phase === "queued" ? 0 : percent
          }
          data-indeterminate={animated || undefined}
        >
          <span
            className={css.bar}
            style={
              animated
                ? undefined
                : {
                    transform: `scaleX(${String(phase === "queued" ? 0 : fraction)})`,
                  }
            }
          />
        </div>
      )}
    </li>
  );
}
