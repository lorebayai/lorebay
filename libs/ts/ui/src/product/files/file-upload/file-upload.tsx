"use client";

import {
  FileInput as UiFileInput,
  FileInputDropzone as UiFileInputDropzone,
} from "@ui-sdk/react/file-input";
import { Check } from "lucide-react";
import type { ReactNode } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { OutcomeLine } from "../../../patterns/outcome-line";
import { Button } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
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
  phase: "queued" | "sending" | "refused" | "failed" | "sent";
  received: number;
  indeterminate?: boolean;
  progressLabel: string;
  statusLabel?: string;
  message?: string;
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
  phase,
  received,
  indeterminate = false,
  progressLabel,
  statusLabel,
  message,
  dismissLabel,
  refreshLabel,
  phone = false,
  onRetry,
  onDismiss,
  onRefresh,
}: FileUploadRowProps) {
  const format = useFormats();
  const active = phase === "queued" || phase === "sending";
  const animated = phase === "sending" && indeterminate;
  const fraction = size > 0 ? Math.min(1, Math.max(0, received / size)) : 0;
  const percent = Math.round(fraction * 100);
  const buttonSize = phone ? "touch" : "sm";

  return (
    <li className={css.row} data-phase={phase} data-phone={phone || undefined}>
      <div className={css.head}>
        <div className={css.meta}>
          <bdi className={css.name} dir="auto">
            {name}
          </bdi>
          <span className={css.size}>{format.size(size)}</span>
        </div>
        {(phase === "refused" || phase === "failed" || phase === "sent") && (
          <div className={css.actions}>
            {phase === "sent" && onRefresh && refreshLabel && (
              <Button variant="ghost" size={buttonSize} onClick={onRefresh}>
                {refreshLabel}
              </Button>
            )}
            {onDismiss && (
              <Button variant="ghost" size={buttonSize} onClick={onDismiss}>
                {dismissLabel}
              </Button>
            )}
          </div>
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
      {active && statusLabel && (
        <p className={css.status} aria-live="polite">
          {statusLabel}
        </p>
      )}
      {phase === "sent" && (
        <p className={css.sent} role="status">
          <Icon icon={Check} className={css.sentIcon} />
          <span>{statusLabel}</span>
        </p>
      )}
      {(phase === "refused" || phase === "failed") && (
        <OutcomeLine
          className={css.outcome}
          outcome={{ kind: phase, message }}
          onRetry={phase === "failed" ? onRetry : undefined}
        />
      )}
    </li>
  );
}
