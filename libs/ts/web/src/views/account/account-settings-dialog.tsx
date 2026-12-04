"use client";

import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { Button } from "@lorebay/ui/button";
import { ActionDialog } from "../../shell/dialog-parts";
import type { ReactNode } from "react";

export type AccountSettingsDialogProps = {
  title: string;
  compact?: boolean;
  description?: ReactNode;
  hideFooter?: boolean;
  hideCancel?: boolean;
  onClose: () => void;
  onCancel?: () => void;
  sections?: readonly ConfirmDialogSection[];
  cancelLabel?: string;
  action?: {
    label: string;
    onClick: () => void;
    danger?: boolean;
    variant?: "danger" | "secondary";
    disabled?: boolean;
  };
  children: ReactNode;
};

export function AccountSettingsDialog({
  title,
  compact,
  description,
  hideFooter,
  hideCancel,
  onClose,
  onCancel = onClose,
  sections,
  cancelLabel = "Cancel",
  action,
  children,
}: AccountSettingsDialogProps) {
  if (action?.danger) {
    return (
      <ConfirmDialog
        key={compact ? "sheet" : "dialog"}
        open
        title={title}
        description={description}
        tone="danger"
        layout="sectioned"
        {...(sections
          ? { variant: "counted-effects", sections }
          : { variant: "with-consequences" })}
        presentation={compact ? "sheet" : "auto"}
        confirmLabel={action.label}
        confirmDisabled={action.disabled}
        cancelLabel={cancelLabel}
        onConfirm={action.onClick}
        onOpenChange={(open, details) => {
          if (open || details.reason === "action") return;
          if (details.reason === "close-press") onCancel();
          else onClose();
        }}
      >
        {children}
      </ConfirmDialog>
    );
  }
  const cancel = !hideCancel && (
    <Button
      size={compact ? "touch" : "page-action"}
      variant="secondary"
      onClick={onCancel}
    >
      {cancelLabel}
    </Button>
  );
  const primary = action && (
    <Button
      data-dialog-submit=""
      size={compact ? "touch" : "page-action"}
      variant={action.variant ?? "primary"}
      disabled={action.disabled}
      onClick={action.onClick}
    >
      {action.label}
    </Button>
  );
  return (
    <ActionDialog
      backLabel="Back to settings"
      title={title}
      phone={Boolean(compact)}
      onClose={onClose}
      actions={
        hideFooter ? undefined : (
          <>
            {primary}
            {cancel}
          </>
        )
      }
    >
      {children}
    </ActionDialog>
  );
}
