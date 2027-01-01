"use client";

import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { useTranslations } from "#translator";
import { useState, type ReactNode } from "react";

export function SettingsSheet({
  title,
  open,
  onOpenChange,
  finalFocus,
  children,
}: {
  title: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  finalFocus?: () => HTMLElement | null;
  children: ReactNode;
}) {
  const t = useTranslations();
  const [present, setPresent] = useState(open);
  if (open && !present) setPresent(true);
  if (!open && !present) return null;
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      onOpenChangeComplete={setPresent}
      presentation="sheet"
    >
      <DialogBackdrop />
      <DialogContent
        layout="divided"
        initialFocus="content"
        finalFocus={finalFocus}
      >
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogClose />
        </DialogHeader>
        <DialogBody>{children}</DialogBody>
        <DialogFooter>
          <DialogClose render={<Button size="touch" variant="primary" />}>
            {t("web.shell.dialogParts.done")}
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
