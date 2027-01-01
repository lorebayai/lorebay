"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Card, CardTitle } from "@lorebay/ui/card";
import { DialogFooter } from "@lorebay/ui/dialog";
import { Notice } from "@lorebay/ui/notice";

import { ActionDialog } from "../../shell/dialog-parts";
import { SettingsSection } from "../../shell/settings-section";
import { type ExportDialogData, type ExportRowData } from "./export-row";
import css from "./export-progress.module.css";

export type ExportViewDialog = ExportDialogData & {
  readonly pending: boolean;
  readonly error?: string;
  readonly onConfirm: () => void;
  readonly onClose: () => void;
};

export function ExportPanel({
  row,
  dialog,
  compact = false,
}: {
  row: ExportRowData;
  dialog?: ExportViewDialog;
  compact?: boolean;
}) {
  const sheetAction = row.sheetAction ?? row.action;
  const sheetHint = row.sheetHint ?? row.hint;
  return (
    <>
      <Card className={css.sheet} data-compact={compact ? "" : undefined}>
        <div className={css.sheetMain}>
          <CardTitle variant="record" className={css.sheetTitle}>
            {row.sheetTitle ?? row.label}
          </CardTitle>
          <div className={css.sheetBody}>
            <div className={css.sheetValue}>{row.sheetValue ?? row.value}</div>
            {sheetHint && <div className={css.sheetHint}>{sheetHint}</div>}
          </div>
        </div>
        {sheetAction && (
          <DialogFooter
            className={css.sheetActions}
            data-compact={compact ? "" : undefined}
            data-ends-as-dialog=""
          >
            {sheetAction}
          </DialogFooter>
        )}
      </Card>
      {dialog && (
        <ActionDialog
          title={dialog.title}
          backLabel={dialog.backLabel}
          description={dialog.description}
          phone={compact}
          full
          onClose={() => {
            if (!dialog.pending) dialog.onClose();
          }}
          actions={
            <>
              <Button
                size="page-action"
                disabled={dialog.pending}
                onClick={dialog.onClose}
              >
                {dialog.cancelLabel}
              </Button>
              <Button
                variant="primary"
                size="page-action"
                loading={dialog.pending}
                loadingLabel={dialog.label}
                onClick={() => {
                  if (!dialog.pending) dialog.onConfirm();
                }}
              >
                {dialog.label}
              </Button>
            </>
          }
        >
          {dialog.children}
          {dialog.error && (
            <Notice role="alert" tone="danger" variant="tinted">
              {dialog.error}
            </Notice>
          )}
        </ActionDialog>
      )}
    </>
  );
}

export function ExportView({
  title,
  row,
  dialog,
  compact,
}: {
  title?: string;
  row: ExportRowData;
  dialog?: ExportViewDialog;
  compact?: boolean;
}) {
  const t = useTranslations();
  return (
    <SettingsSection
      title={title ?? t("web.dataExport.page.title")}
      width="sheet"
    >
      {(frame) => (
        <ExportPanel
          row={row}
          dialog={dialog}
          compact={compact ?? frame.compact}
        />
      )}
    </SettingsSection>
  );
}
