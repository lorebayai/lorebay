"use client";

import { useTranslations } from "#translator";
import {
  Dialog as UiDialog,
  DialogTrigger as UiDialogTrigger,
  DialogBackdrop as UiDialogBackdrop,
  DialogContent as UiDialogContent,
  DialogTitle as UiDialogTitle,
  DialogClose as UiDialogClose,
  DialogShortcut as UiDialogShortcut,
} from "@ui-sdk/react/dialog";
import { X } from "lucide-react";
import {
  createContext,
  useContext,
  useState,
  type ComponentProps,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import {
  createSheetParts,
  useSheetPartRef,
  type SheetParts,
} from "../sheet-motion/sheet-parts";
import sheetStyles from "../sheet-motion/sheet-motion.module.css";
import { useSheetMotion } from "../sheet-motion/use-sheet-motion";
import styles from "./dialog.module.css";

export type DialogProps = ComponentProps<typeof UiDialog>;

const DialogSheet = createContext<{ fade: boolean; parts: SheetParts } | null>(
  null,
);

export function Dialog({ presentation = "auto", ...props }: DialogProps) {
  const { motion, handleOpenChange, handleOpenChangeComplete } =
    useSheetMotion(props);
  const [parts] = useState(() => createSheetParts("dialog"));
  return (
    <DialogSheet.Provider value={{ fade: motion.fade, parts }}>
      <UiDialog
        {...props}
        presentation={presentation}
        onOpenChange={handleOpenChange}
        onOpenChangeComplete={handleOpenChangeComplete}
      />
    </DialogSheet.Provider>
  );
}

export type DialogTriggerProps = Omit<
  ComponentProps<typeof UiDialogTrigger>,
  "className"
> & { className?: string };

export function DialogTrigger({ className, ...props }: DialogTriggerProps) {
  return (
    <UiDialogTrigger {...props} className={cx(styles.trigger, className)} />
  );
}

export type DialogBackdropProps = Omit<
  ComponentProps<typeof UiDialogBackdrop>,
  "className"
> & { className?: string };

export function DialogBackdrop({
  className,
  ref,
  ...props
}: DialogBackdropProps) {
  const sheet = useContext(DialogSheet);
  const backdropRef = useSheetPartRef(ref, sheet?.parts.bindBackdrop);
  return (
    <UiDialogBackdrop
      {...props}
      ref={backdropRef}
      className={cx(styles.backdrop, sheetStyles.backdrop, className)}
    />
  );
}

export type DialogContentProps = Omit<
  ComponentProps<typeof UiDialogContent>,
  "className"
> & { className?: string; layout?: "divided" | "full" | "form" };

export function DialogContent({
  className,
  layout,
  ref,
  ...props
}: DialogContentProps) {
  const sheet = useContext(DialogSheet);
  const contentRef = useSheetPartRef(ref, sheet?.parts.bindContent);
  return (
    <UiDialogContent
      {...props}
      ref={contentRef}
      className={cx(styles.content, sheetStyles.content, className)}
      data-sheet-fade={sheet?.fade || undefined}
      {...(layout && { "data-layout": layout })}
    />
  );
}

export type DialogTitleProps = Omit<
  ComponentProps<typeof UiDialogTitle>,
  "className"
> & { className?: string };

export function DialogTitle({ className, ...props }: DialogTitleProps) {
  return <UiDialogTitle {...props} className={cx(styles.title, className)} />;
}

export { DialogHeader, type DialogHeaderProps } from "./dialog-header";

export { DialogBody, type DialogBodyProps } from "./dialog-body";

export {
  DialogDescription,
  type DialogDescriptionProps,
} from "./dialog-description";

export type DialogCloseProps = Omit<
  ComponentProps<typeof UiDialogClose>,
  "className"
> & { className?: string };

export function DialogClose({
  className,
  children,
  ...props
}: DialogCloseProps) {
  const t = useTranslations();
  const iconOnly = children == null;
  return (
    <UiDialogClose
      aria-label={iconOnly ? t("ui.primitives.dialog.close") : undefined}
      {...props}
      className={cx(styles.close, className)}
      data-icon-only={iconOnly ? "" : undefined}
    >
      {children ?? <Icon icon={X} />}
    </UiDialogClose>
  );
}

export type DialogShortcutProps = Omit<
  ComponentProps<typeof UiDialogShortcut>,
  "className"
> & { className?: string };

export function DialogShortcut({ className, ...props }: DialogShortcutProps) {
  return (
    <UiDialogShortcut {...props} className={cx(styles.shortcut, className)} />
  );
}

export {
  DialogFooter,
  arrangeDialogActions,
  useDialogFooterStacked,
  type DialogFooterProps,
} from "./dialog-footer";
