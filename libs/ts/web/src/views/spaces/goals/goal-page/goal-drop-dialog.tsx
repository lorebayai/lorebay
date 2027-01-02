"use client";

import { useTranslations } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Input, useScalarLimit } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { useId } from "react";

const maxReasonLength = 2_000;

export interface GoalDropDialogViewProps {
  goalTitle: string;
  reason: string;
  onReasonChange: (value: string) => void;
  preview?: readonly string[];
  previewLoading?: boolean;
  previewError?: string;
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
    <div aria-label={t("web.goalPages.page.dropPreviewHeading")}>
      {previewLoading ? (
        <p>{t("web.goalPages.page.dropPreviewLoading")}</p>
      ) : previewError ? (
        <Notice role="alert">{previewError}</Notice>
      ) : preview && preview.length > 0 ? (
        <ul>
          {preview.map((line, index) => (
            <li key={index}>{line}</li>
          ))}
        </ul>
      ) : (
        <p>{t("web.goalPages.page.dropPreviewEmpty")}</p>
      )}
    </div>
  );
  const notice =
    changedNotice || submitError ? (
      <Notice role="alert">
        {changedNotice ?? submitError}
        {changedNotice && submitError ? ` ${submitError}` : ""}
      </Notice>
    ) : undefined;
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
        <div>
          <label htmlFor={inputId}>
            {t("web.goalPages.page.dropReasonLabel")}
          </label>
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
            <p id={errorId} role="alert">
              {submitError}
            </p>
          )}
        </div>
      }
      reasonFilled={Boolean(trimmed)}
      blockedLabel={t("web.goalPages.page.dropBlockedLabel")}
      cancelLabel={t("web.goalPages.page.dropCancel")}
      confirmLabel={t("web.goalPages.page.dropSubmit")}
      confirmLoading={pending}
      confirmDisabled={pending || previewLoading}
      keepOnOutsidePress={reason.length > 0}
      notice={notice}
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
