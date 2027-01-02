"use client";

import { useTranslations } from "#translator";
import {
  ConfirmDialog,
  type ConfirmDialogRow,
} from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";

export interface GoalChangeRow {
  id: string;
  label: string;
  before: string;
  after: string;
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
  const facts: ConfirmDialogRow[] = rows.map((row) => [
    row.label,
    t("web.goalPages.page.fieldArrow", {
      before: row.before,
      after: row.after,
    }),
    row.id,
  ]);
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
      facts={facts}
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
