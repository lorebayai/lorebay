"use client";

import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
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
      </DialogContent>
    </Dialog>
  );
}
