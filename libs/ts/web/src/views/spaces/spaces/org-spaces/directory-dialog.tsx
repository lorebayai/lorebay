"use client";

import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogTitle,
} from "@lorebay/ui/dialog";
import type { ReactNode, RefObject } from "react";
import css from "./directory-dialog.module.css";

export function DirectoryDialog({
  lifecycle,
  phone,
  full,
  size = "read",
  hidePhoneClose = false,
  onClose,
  title,
  children,
  footer,
  equalActions,
  origin,
}: {
  lifecycle?: OverlayLifecycle;
  phone: boolean;
  full?: boolean;
  size?: "question" | "read";
  hidePhoneClose?: boolean;
  onClose: () => void;
  title: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  equalActions?: boolean;
  origin?: RefObject<HTMLElement | null>;
}) {
  return (
    <Dialog
      open={lifecycle?.open ?? true}
      onOpenChangeComplete={lifecycle?.onOpenChangeComplete}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      presentation={phone ? "sheet" : "dialog"}
    >
      <DialogBackdrop />
      <DialogContent
        inert={lifecycle?.open === false}
        className={css.dialog}
        data-size={size}
        data-full={full || undefined}
        data-mobile={phone || undefined}
        finalFocus={origin && (() => origin.current)}
      >
        <div className={css.head}>
          <DialogTitle className={css.title}>{title}</DialogTitle>
          {!(phone && hidePhoneClose) && <DialogClose className={css.close} />}
        </div>
        <div className={css.body}>{children}</div>
        {footer && (
          <DialogFooter
            className={css.foot}
            data-equal={equalActions || undefined}
          >
            {footer}
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}
