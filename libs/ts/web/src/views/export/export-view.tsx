"use client";

import { useTranslations } from "#translator";
import { Card, CardTitle } from "@lorebay/ui/card";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { DialogFooter } from "@lorebay/ui/dialog";
import { Notice } from "@lorebay/ui/notice";
import { useRef } from "react";

import { ConfirmDialogPresence } from "../../shell/confirm-dialog-presence";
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
  const cardRef = useRef<HTMLDivElement>(null);
  const openerRef = useRef<HTMLElement | null>(null);
  const sheetAction = row.sheetAction ?? row.action;
  const sheetHint = row.sheetHint ?? row.hint;
  return (
    <>
      <Card
        ref={cardRef}
        className={css.sheet}
        data-compact={compact ? "" : undefined}
        onClickCapture={(event) => {
          if (event.target instanceof Element) {
            const trigger = event.target.closest<HTMLElement>("button");
            if (trigger) openerRef.current = trigger;
          }
        }}
      >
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
      <ConfirmDialogPresence
        selection={dialog}
        presentation={compact ? "sheet" : "dialog"}
      >
        {(current, presence) => (
          <ConfirmDialog
            {...presence}
            className={css.dialog}
            role="dialog"
            presentation={compact ? "sheet" : "dialog"}
            title={current.title}
            description={current.description}
            cancelLabel={current.cancelLabel}
            confirmLabel={current.label}
            confirmLoading={current.pending}
            confirmLoadingLabel={current.label}
            dismissible={!current.pending}
            notice={
              current.error ? (
                <Notice role="alert" tone="danger" variant="tinted">
                  {current.error}
                </Notice>
              ) : undefined
            }
            finalFocus={() => {
              const opener = openerRef.current;
              if (opener?.isConnected) return opener;
              return (
                cardRef.current?.querySelector<HTMLElement>("button") ?? null
              );
            }}
            onOpenChange={(open, details) => {
              if (open || current.pending) return;
              if (details.returnValue !== "confirm") {
                current.onClose();
                return;
              }
              details.cancel();
              current.onConfirm();
            }}
          >
            {current.children}
          </ConfirmDialog>
        )}
      </ConfirmDialogPresence>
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
