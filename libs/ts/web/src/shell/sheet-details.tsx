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
  DialogTrigger,
} from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import css from "./sheet-details.module.css";

/** A sheet's closed facts line: expands in place on desktop with a down arrow, or opens a bottom sheet with Back on phones. */
export function SheetDetails({
  label,
  phone = false,
  phoneLabel,
  backLabel,
  defaultOpen,
  children,
}: {
  label: ReactNode;
  phone?: boolean;
  phoneLabel?: ReactNode;
  backLabel: string;
  defaultOpen?: boolean;
  children?: ReactNode;
}) {
  if (!children) return null;
  if (phone) {
    const sheetTitle = phoneLabel ?? label;
    return (
      <Dialog presentation="sheet">
        <DialogTrigger
          render={
            <Button
              variant="ghost"
              size="sm"
              trailingIcon={ChevronRight}
              className={css.phoneDetails}
            />
          }
        >
          {sheetTitle}
        </DialogTrigger>
        <DialogBackdrop />
        <DialogContent layout="divided">
          <DialogHeader>
            <DialogTitle>{sheetTitle}</DialogTitle>
          </DialogHeader>
          <DialogBody>
            <div className={css.details}>{children}</div>
          </DialogBody>
          <DialogFooter>
            <DialogClose render={<Button variant="secondary" size="touch" />}>
              {backLabel}
            </DialogClose>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    );
  }
  return (
    <Disclosure defaultOpen={defaultOpen}>
      <DisclosureTrigger variant="detail">{label}</DisclosureTrigger>
      <DisclosurePanel>
        <div className={css.details}>{children}</div>
      </DisclosurePanel>
    </Disclosure>
  );
}
