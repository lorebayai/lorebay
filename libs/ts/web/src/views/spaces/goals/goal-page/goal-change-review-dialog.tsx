"use client";

import { useTranslations } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
import css from "./goal-change-review-dialog.module.css";

export interface GoalChangeRow {
  id: string;
  label: string;
  before: string;
  after: string;
  emphasis?: "large" | "words";
}

export interface GoalChangeReviewDialogProps {
  goalTitle: string;
  rows: readonly GoalChangeRow[];
  pending?: boolean;
  error?: string;
  phone: boolean;
  onBack: () => void;
  onConfirm: () => void;
}

export function GoalChangeReviewDialog({
  goalTitle,
  rows,
  pending = false,
  error,
  phone,
  onBack,
  onConfirm,
}: GoalChangeReviewDialogProps) {
  const t = useTranslations();
  const consequences = (
    <dl className={css.list}>
      {rows.map((row) => (
        <div key={row.id} className={css.row}>
          <dt className={css.label}>{row.label}</dt>
          {row.emphasis === "words" ? (
            <dd className={css.diff}>
              <del className={css.removed}>{row.before}</del>
              <ins className={css.added}>{row.after}</ins>
            </dd>
          ) : (
            <dd
              className={row.emphasis === "large" ? css.valueLarge : css.value}
            >
              {t("web.goalPages.page.fieldArrow", {
                before: row.before,
                after: row.after,
              })}
            </dd>
          )}
        </div>
      ))}
    </dl>
  );
  return (
    <ConfirmDialog
      open
      presentation={phone ? "sheet" : "dialog"}
      variant="with-consequences"
      width="reading"
      title={t("web.goalPages.page.changeReviewTitle")}
      description={t("web.goalPages.page.changeReviewDescription", {
        goal: `\u2068${goalTitle}\u2069`,
      })}
      consequences={consequences}
      notice={error ? <Notice role="alert">{error}</Notice> : undefined}
      cancelLabel={t("web.goalPages.page.backToEdit")}
      confirmLabel={t("web.goalPages.page.saveChanges")}
      confirmLoading={pending}
      confirmDisabled={pending || rows.length === 0}
      keepOnOutsidePress
      onOpenChange={(open, details) => {
        if (open) return;
        if (pending) {
          details.cancel();
          return;
        }
        if (details.returnValue !== "confirm") {
          onBack();
          return;
        }
        details.cancel();
        onConfirm();
      }}
    />
  );
}
