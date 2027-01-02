"use client";

import {
  FileInput as UiFileInput,
  FileInputDropzone as UiFileInputDropzone,
} from "@ui-sdk/react/file-input";
import { Ellipsis, X } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { DrawerDescription, DrawerTrigger } from "../../../primitives/drawer";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "../../../patterns/phone-sheet";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { cx } from "../../../styles/cx";
import { FileThumbnail, type FileKind } from "../file-thumbnail";
import css from "./file-upload.module.css";
import grid from "./file-upload-grid.module.css";

export interface FileDropProps {
  disabled?: boolean;
  fill?: boolean;
  className?: string;
  onDrop: (files: File[]) => void;
  children: ReactNode;
}

export function FileDrop({
  disabled = false,
  fill = false,
  className,
  onDrop,
  children,
}: FileDropProps) {
  if (disabled) {
    return (
      <div className={className} data-fill={fill || undefined}>
        {children}
      </div>
    );
  }
  return (
    <UiFileInput
      multiple
      value={[]}
      announcement={() => null}
      className={css.dropRoot}
      data-fill={fill || undefined}
      onValueChange={(files, details) => {
        details.cancel();
        if (files.length) onDrop(files);
      }}
    >
      {() => (
        <UiFileInputDropzone
          className={cx(css.dropzone, className)}
          data-fill={fill || undefined}
        >
          {({ dragging }) => (
            <div
              className={css.dropInner}
              data-dragging={dragging || undefined}
              data-fill={fill || undefined}
            >
              {children}
            </div>
          )}
        </UiFileInputDropzone>
      )}
    </UiFileInput>
  );
}

export function FileUploadList({
  phone,
  embedded,
  className,
  ...props
}: ComponentProps<"ul"> & { phone?: boolean; embedded?: boolean }) {
  return (
    <ul
      {...props}
      className={cx(grid.list, className)}
      data-phone={phone || undefined}
      data-embedded={embedded || undefined}
      role="list"
    />
  );
}

export interface FileUploadRowProps {
  name: string;
  size: number;
  kind?: FileKind;
  previewSrc?: string;
  phase: "chosen" | "queued" | "sending" | "refused" | "failed" | "sent";
  received: number;
  indeterminate?: boolean;
  progressLabel: string;
  statusLabel?: string;
  message?: string;
  retryLabel: string;
  retryAriaLabel?: string;
  removeLabel: string;
  removeAriaLabel?: string;
  refreshLabel: string;
  refreshAriaLabel?: string;
  moreLabel: string;
  phone?: boolean;
  standalone?: boolean;
  onRetry?: () => void;
  onDismiss?: (row: HTMLLIElement) => void;
  onRefresh?: () => void;
  onOpenRefused?: () => void;
}

function UploadThumbnail({
  name,
  kind,
  previewSrc,
}: Pick<FileUploadRowProps, "name" | "kind" | "previewSrc">) {
  const [failedSrc, setFailedSrc] = useState<string>();
  const extension = name.match(/\.([a-z0-9]{1,5})$/iu)?.[1]?.toLowerCase();
  return (
    <span className={grid.thumbnail} aria-hidden="true">
      {previewSrc && previewSrc !== failedSrc ? (
        <img
          src={previewSrc}
          alt=""
          onError={() => {
            setFailedSrc(previewSrc);
          }}
        />
      ) : extension && kind !== "document" && kind !== "pdf" ? (
        <svg className={css.extension} viewBox="0 0 40 40">
          <path d="M7 3.5H24L33 12.5V36.5H7Z M24 3.5V12.5H33" />
          <text
            x="20"
            y="27"
            textAnchor="middle"
            textLength={extension.length > 3 ? 20 : undefined}
            lengthAdjust="spacingAndGlyphs"
          >
            {extension}
          </text>
        </svg>
      ) : (
        <FileThumbnail
          fit="wide"
          preview={{ kind: "cover", file: { kind: kind ?? "document" } }}
        />
      )}
    </span>
  );
}

function UploadProgress({
  size,
  phase,
  received,
  indeterminate,
  progressLabel,
}: Pick<
  FileUploadRowProps,
  "size" | "phase" | "received" | "indeterminate" | "progressLabel"
>) {
  const waiting = phase === "queued";
  const animated = !waiting && indeterminate;
  const fraction =
    !waiting && size > 0 ? Math.min(1, Math.max(0, received / size)) : 0;

  return (
    <div
      className={css.track}
      role="progressbar"
      aria-label={progressLabel}
      aria-valuenow={animated ? undefined : Math.round(fraction * 100)}
      data-indeterminate={animated || undefined}
    >
      <span
        className={css.bar}
        style={
          animated ? undefined : { transform: `scaleX(${String(fraction)})` }
        }
      />
    </div>
  );
}

export function FileUploadRow(props: FileUploadRowProps) {
  const {
    name,
    kind,
    previewSrc,
    phase,
    statusLabel,
    message,
    phone,
    standalone,
    retryLabel,
    retryAriaLabel,
    removeLabel,
    removeAriaLabel,
    refreshLabel,
    refreshAriaLabel,
    moreLabel,
    onRetry,
    onDismiss,
    onRefresh,
    onOpenRefused,
  } = props;
  const words = useId();
  const row = useRef<HTMLLIElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const removing = useRef(false);
  const retrying = useRef(false);
  const active = phase === "queued" || phase === "sending";
  const error = phase === "refused" || phase === "failed";
  const reason = error ? message : statusLabel;
  const retry = phase === "failed" ? onRetry : undefined;
  const refresh = phase === "sent" ? onRefresh : undefined;
  const action = retry ?? refresh;
  const actionLabel = retry ? retryLabel : refreshLabel;
  const actionName = retry ? retryAriaLabel : refreshAriaLabel;
  const openRefused = phase === "refused" ? onOpenRefused : undefined;
  useLayoutEffect(() => {
    if (!active || !retrying.current) return;
    retrying.current = false;
    row.current?.focus({ preventScroll: true });
  }, [active]);
  const thumbnail = (
    <UploadThumbnail name={name} kind={kind} previewSrc={previewSrc} />
  );
  const more = (
    <IconButton
      className={grid.end}
      icon={Ellipsis}
      size="touch"
      label={moreLabel}
      ref={trigger}
    />
  );

  return (
    <li
      ref={row}
      className={grid.row}
      data-file-row=""
      data-phase={phase}
      data-phone={phone || undefined}
      data-standalone={standalone || undefined}
      tabIndex={-1}
    >
      {thumbnail}
      <span className={grid.copy}>
        <bdi className={grid.name} id={words}>
          {name}
        </bdi>
        {reason && (
          <span
            className={cx(grid.description, error && css.error)}
            role={error ? "alert" : undefined}
          >
            {error && (
              <VisuallyHidden>
                <bdi>{name}</bdi>{" "}
              </VisuallyHidden>
            )}
            <span>{reason}</span>
          </span>
        )}
      </span>
      {active && <UploadProgress {...props} />}
      {openRefused && (
        <button
          type="button"
          className={grid.open}
          aria-labelledby={words}
          onClick={openRefused}
        />
      )}
      {!active &&
        (phone ? (
          (action || onDismiss || openRefused) && (
            <PhoneSheet>
              {!openRefused && (
                <DrawerTrigger
                  render={
                    <button
                      type="button"
                      tabIndex={-1}
                      className={grid.open}
                      aria-labelledby={words}
                    />
                  }
                />
              )}
              <DrawerTrigger render={more} />
              <PhoneSheetContent
                variant="question"
                className={css.sheet}
                title={
                  <>
                    {thumbnail}
                    <bdi>{name}</bdi>
                  </>
                }
                detail={
                  reason && (
                    <DrawerDescription
                      render={<span />}
                      className={cx(css.sheetReason, error && css.error)}
                    >
                      {reason}
                    </DrawerDescription>
                  )
                }
                finalFocus={() =>
                  removing.current ? null : (trigger.current ?? row.current)
                }
              >
                {action && (
                  <PhoneSheetAction
                    variant="primary"
                    aria-label={actionName}
                    onClick={() => {
                      retrying.current = Boolean(retry);
                      action();
                    }}
                  >
                    {actionLabel}
                  </PhoneSheetAction>
                )}
                {onDismiss && (
                  <PhoneSheetAction
                    variant="secondary"
                    aria-label={removeAriaLabel}
                    onClick={() => {
                      removing.current = true;
                      if (row.current) onDismiss(row.current);
                    }}
                  >
                    {removeLabel}
                  </PhoneSheetAction>
                )}
              </PhoneSheetContent>
            </PhoneSheet>
          )
        ) : (
          <>
            {action && (
              <Button
                className={css.action}
                data-upload-action=""
                variant="secondary"
                aria-label={actionName}
                onClick={action}
              >
                {actionLabel}
              </Button>
            )}
            {onDismiss && (
              <IconButton
                className={grid.end}
                icon={X}
                label={removeAriaLabel ?? removeLabel}
                onClick={() => {
                  if (row.current) onDismiss(row.current);
                }}
              />
            )}
          </>
        ))}
    </li>
  );
}
