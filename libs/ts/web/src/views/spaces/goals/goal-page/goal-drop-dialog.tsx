"use client";

import { useTranslations } from "#translator";
import { ImpactSummary, type ImpactFigure } from "@lorebay/ui/change-summary";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { Input, useScalarLimit } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { useId } from "react";
import type { DropPreviewEffects } from "../../../../api/goals";
import css from "./goal-drop-dialog.module.css";

const maxReasonLength = 2_000;

export interface GoalDropDialogViewProps {
  goalTitle: string;
  reason: string;
  onReasonChange: (value: string) => void;
  effects?: DropPreviewEffects;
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
  effects,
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
  const title = t("web.goalPages.page.dropTitle", {
    goal: `\u2068${goalTitle}\u2069`,
  });
  if (previewError && !previewLoading) {
    return (
      <ConfirmDialog
        open
        presentation={phone ? "sheet" : "dialog"}
        variant="with-consequences"
        layout="impact"
        width="reading"
        title={title}
        consequences={
          <div
            className={css.consequences}
            aria-label={t("web.goalPages.page.dropPreviewHeading")}
          >
            {changedNotice && <Notice role="alert">{changedNotice}</Notice>}
            <Notice role="alert">{previewError}</Notice>
          </div>
        }
        cancelLabel={t("web.goalPages.page.dropCancel")}
        confirmLabel={t("web.goalPages.page.dropRetry")}
        confirmDisabled={!onRetryPreview}
        keepOnOutsidePress={reason.length > 0}
        onOpenChange={(open, details) => {
          if (open) return;
          if (details.returnValue !== "confirm") {
            onClose();
            return;
          }
          details.cancel();
          onRetryPreview?.();
        }}
      />
    );
  }
  const trimmed = reason.trim();
  const figures: ImpactFigure[] = effects
    ? [
        {
          id: "canceled",
          count: effects.canceled_tasks,
          label: t("web.goalPages.page.dropCanceledTasks"),
        },
        {
          id: "withdrawn",
          count: effects.withdrawn_requests,
          label: t("web.goalPages.page.dropWithdrawnRequests"),
        },
        {
          id: "told",
          count: effects.told_tasks,
          label: t("web.goalPages.page.dropToldTasks"),
          tone: "muted",
        },
      ]
    : [];
  const hasNumbers = figures.some(({ count }) => count > 0);
  const releasedAgent = effects?.released_agent ?? null;
  const consequences = (
    <div
      className={css.consequences}
      aria-label={t("web.goalPages.page.dropPreviewHeading")}
    >
      {changedNotice && <Notice role="alert">{changedNotice}</Notice>}
      {previewLoading ? (
        <p className={css.muted}>
          {t("web.goalPages.page.dropPreviewLoading")}
        </p>
      ) : hasNumbers || releasedAgent ? (
        <>
          {hasNumbers && <ImpactSummary figures={figures} />}
          {releasedAgent && (
            <p className={css.muted}>
              {t("web.goalPages.page.dropAgentStops", {
                agent: `\u2068${releasedAgent}\u2069`,
              })}
            </p>
          )}
        </>
      ) : (
        <p className={css.muted}>{t("web.goalPages.page.dropPreviewEmpty")}</p>
      )}
    </div>
  );
  const confirmUnavailable =
    pending || previewLoading || previewBlocked || effects === undefined;
  return (
    <ConfirmDialog
      open
      presentation={phone ? "sheet" : "dialog"}
      variant="required-reason"
      tone="danger"
      layout="impact"
      width="reading"
      title={title}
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
