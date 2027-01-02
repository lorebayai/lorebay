"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { Input, useScalarLimit } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { useId } from "react";
import css from "./goal-drop-dialog.module.css";

const maxReasonLength = 2_000;

export interface GoalDropDialogViewProps {
  goalTitle: string;
  reason: string;
  onReasonChange: (value: string) => void;
  preview?: readonly string[];
  previewLoading?: boolean;
  previewError?: string;
  previewBlocked?: boolean;
  onRetryPreview?: () => void;
  submitError?: string;
  changedNotice?: string;
  pending?: boolean;
  phone: boolean;
  onClose: () => void;
  onConfirm: () => void;
}

export function GoalDropDialogView({
  goalTitle,
  reason,
  onReasonChange,
  preview,
  previewLoading = false,
  previewError,
  previewBlocked = false,
  onRetryPreview,
  submitError,
  changedNotice,
  pending = false,
  phone,
  onClose,
  onConfirm,
}: GoalDropDialogViewProps) {
  const t = useTranslations();
  const inputId = useId();
  const errorId = useId();
  const oneLine = (value: string) => value.replace(/[\r\n]+/gu, " ");
  const { composition, limitChange } = useScalarLimit(
    reason,
    maxReasonLength,
    (next) => {
      onReasonChange(oneLine(next));
    },
  );
  const trimmed = reason.trim();
  const consequences = (
    <div
      className={css.consequences}
      aria-label={t("web.goalPages.page.dropPreviewHeading")}
    >
      {previewLoading ? (
        <p className={css.muted}>
          {t("web.goalPages.page.dropPreviewLoading")}
        </p>
      ) : previewError ? (
        <div className={css.previewError}>
          <Notice role="alert">{previewError}</Notice>
          {onRetryPreview && (
            <Button type="button" size="sm" onClick={onRetryPreview}>
              {t("web.goalPages.page.dropRetry")}
            </Button>
          )}
        </div>
      ) : preview && preview.length > 0 ? (
        <ul className={css.list}>
          {preview.map((line, index) => (
            <li key={index} className={css.item}>
              {line}
            </li>
          ))}
        </ul>
      ) : (
        <p className={css.muted}>{t("web.goalPages.page.dropPreviewEmpty")}</p>
      )}
    </div>
  );
  const confirmUnavailable =
    pending ||
    previewLoading ||
    previewBlocked ||
    Boolean(previewError) ||
    preview === undefined;
  return (
    <ConfirmDialog
      open
      presentation={phone ? "sheet" : "dialog"}
      variant="required-reason"
      tone="danger"
      layout="impact"
      title={t("web.goalPages.page.dropTitle")}
      description={<bdi>{goalTitle}</bdi>}
      consequences={consequences}
      reason={
        <Field invalid={Boolean(submitError)}>
          <FieldLabel htmlFor={inputId}>
            {t("web.goalPages.page.dropReasonLabel")}
          </FieldLabel>
          <Input
            id={inputId}
            {...composition}
            aria-required
            aria-invalid={Boolean(submitError) || undefined}
            aria-describedby={submitError ? errorId : undefined}
            readOnly={pending}
            value={reason}
            placeholder={t("web.goalPages.page.dropReasonPlaceholder")}
            onChange={(event) => {
              onReasonChange(oneLine(limitChange(event.currentTarget.value)));
            }}
          />
          {submitError && (
            <FieldError id={errorId} role="alert">
              {submitError}
            </FieldError>
          )}
        </Field>
      }
      reasonFilled={Boolean(trimmed)}
      blockedLabel={t("web.goalPages.page.dropBlockedLabel")}
      cancelLabel={t("web.goalPages.page.dropCancel")}
      confirmLabel={t("web.goalPages.page.dropSubmit")}
      confirmLoading={pending}
      confirmDisabled={confirmUnavailable}
      keepOnOutsidePress={reason.length > 0}
      notice={
        changedNotice ? (
          <Notice role="alert">{changedNotice}</Notice>
        ) : undefined
      }
      onOpenChange={(open, details) => {
        if (open) return;
        if (pending) {
          details.cancel();
          return;
        }
        if (details.returnValue !== "confirm") {
          onClose();
          return;
        }
        details.cancel();
        onConfirm();
      }}
    />
  );
}
