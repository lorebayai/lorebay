"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Notice } from "@lorebay/ui/notice";
import { SettingsRows } from "@lorebay/ui/settings-row";
import { Tray } from "@lorebay/ui/tray";

import { ActionDialog } from "../../shell/dialog-parts";
import { SettingsSection } from "../../shell/settings-section";
import {
  ExportRowFrame,
  type ExportDialogData,
  type ExportRowData,
} from "./export-row";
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
  return (
    <>
      <Tray>
        <Card size="tight" className={css.rows}>
          <SettingsRows>
            <ExportRowFrame row={row} compact={compact} />
          </SettingsRows>
        </Card>
      </Tray>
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
    <SettingsSection title={title ?? t("web.dataExport.page.title")}>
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
