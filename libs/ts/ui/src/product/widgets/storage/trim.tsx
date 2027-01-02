"use client";

import { useLocale, useTranslations } from "#translator";
import { useState } from "react";
import { useFormats } from "../../../format";
import { ConfirmDialog } from "../../../patterns/confirm-dialog";
import { Button } from "../../../primitives/button";
import { Field, FieldLabel } from "../../../primitives/field";
import { Input } from "../../../primitives/input";
import { Skeleton } from "../../../primitives/skeleton";
import { formatStorage } from "../../files/storage-bar";
import css from "./trim.module.css";

export type StorageTrimPreview = {
  gb: number;
  versions: number;
  newest: number;
  protected: number;
  more: boolean;
};

export type StorageTrimStatus = {
  state: "running" | "done" | "stopped";
  deleted: number;
  freedGb: number;
  kept: number;
};

export type StorageTrimControls = {
  status?: StorageTrimStatus;
  onOpen: () => void;
};

export function StorageTrimAction({
  onOpen,
  status,
  phone,
  disabled,
}: StorageTrimControls & { phone?: boolean; disabled?: boolean }) {
  const t = useTranslations();
  const locale = useLocale();
  const count = status?.deleted ?? 0;
  const amount = formatStorage(locale, status?.freedGb ?? 0);
  const running = status?.state === "running";
  const stopped = status?.state === "stopped";
  const summary = running
    ? t("ui.fileWidgets.storage.trim.running", { count, amount })
    : stopped
      ? t("ui.fileWidgets.storage.trim.stopped", { count, amount })
      : t("ui.fileWidgets.storage.trim.done", { count, amount });
  return (
    <div className={css.controls}>
      {status && (
        <p role="status" className={css.summary}>
          {summary}
          {status.state === "done" && status.kept > 0 && (
            <>
              {" "}
              {t("ui.fileWidgets.storage.trim.kept", { count: status.kept })}
            </>
          )}
        </p>
      )}
      <Button
        size={phone ? "touch" : "sm"}
        variant="secondary"
        disabled={disabled}
        aria-disabled={running || undefined}
        onClick={running ? undefined : onOpen}
      >
        {stopped
          ? t("ui.fileWidgets.storage.trim.runAgain")
          : t("ui.fileWidgets.storage.trimOlderVersions")}
      </Button>
    </div>
  );
}

type DialogProps = {
  phone?: boolean;
  preview?: StorageTrimPreview;
  error?: "running" | "expired" | "unanswered";
  detail?: string;
  pending?: boolean;
  onClose: () => void;
  onRetry?: () => void;
  onConfirm: (reason: string) => void;
};

export function TrimOlderVersionsDialog({
  phone,
  preview,
  error,
  detail,
  pending = false,
  onClose,
  onRetry,
  onConfirm,
}: DialogProps) {
  const t = useTranslations();
  const locale = useLocale();
  const { number } = useFormats();
  const [reason, setReason] = useState("");
  const title = t("ui.fileWidgets.storage.trim.title");
  const base = {
    open: true,
    title,
    layout: "impact",
    presentation: phone === undefined ? "auto" : phone ? "sheet" : "dialog",
  } as const;
  const confirmation = preview && preview.versions > 0 && !error;
  if (!confirmation)
    return (
      <ConfirmDialog
        {...base}
        cancelLabel={t("ui.fileWidgets.storage.trim.close")}
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
        description={
          error
            ? (detail ??
              t(
                error === "running"
                  ? "ui.fileWidgets.storage.trim.conflict"
                  : error === "expired"
                    ? "ui.fileWidgets.storage.trim.expired"
                    : "ui.fileWidgets.storage.trim.unanswered",
              ))
            : preview
              ? t(
                  preview.protected
                    ? "ui.fileWidgets.storage.trim.nothingProtected"
                    : "ui.fileWidgets.storage.trim.nothing",
                )
              : t("ui.fileWidgets.storage.trim.counting")
        }
        primaryAction={
          onRetry && error && error !== "running" ? (
            <Button onClick={onRetry}>
              {t("ui.fileWidgets.storage.trim.countAgain")}
            </Button>
          ) : undefined
        }
        consequences={
          !preview && !error ? <Skeleton aria-hidden="true" /> : undefined
        }
      />
    );

  const deleteLabel = t("ui.fileWidgets.storage.trim.deleteCount", {
    count: preview.versions,
  });
  return (
    <ConfirmDialog
      {...base}
      tone="danger"
      variant="required-reason"
      keepOnOutsidePress
      cancelLabel={t("ui.fileWidgets.storage.trim.cancel")}
      confirmLabel={deleteLabel}
      blockedLabel={deleteLabel}
      confirmLoading={pending}
      reasonFilled={Boolean(reason.trim())}
      reason={
        <Field>
          <FieldLabel>{t("ui.fileWidgets.storage.trim.reason")}</FieldLabel>
          <Input
            className={css.reason}
            value={reason}
            onChange={(event) => {
              setReason(event.currentTarget.value);
            }}
          />
        </Field>
      }
      onConfirm={() => {
        onConfirm(reason.trim());
      }}
      onOpenChange={(open, event) => {
        if (open) return;
        if (event.returnValue === "confirm" || pending) event.cancel();
        else onClose();
      }}
      consequences={
        <div className={css.impact}>
          <p className={css.amount}>
            <strong>{formatStorage(locale, preview.gb)}</strong>
            {t("ui.fileWidgets.storage.trim.becomesFree")}
          </p>
          <ul className={css.counts}>
            <li>
              <strong>{number(preview.versions)}</strong>
              {t("ui.fileWidgets.storage.trim.older", {
                count: preview.versions,
              })}
            </li>
            <li>
              <strong>{number(preview.newest)}</strong>
              {t("ui.fileWidgets.storage.trim.newest", {
                count: preview.newest,
              })}
            </li>
            <li>
              <strong>{number(preview.protected)}</strong>
              {t("ui.fileWidgets.storage.trim.protected", {
                count: preview.protected,
              })}
            </li>
          </ul>
          {preview.more && (
            <p className={css.summary}>
              {t("ui.fileWidgets.storage.trim.more")}
            </p>
          )}
        </div>
      }
    />
  );
}
