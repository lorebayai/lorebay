import { useTranslations } from "#translator";
import {
  AlertDialog as UiAlertDialog,
  AlertDialogTrigger as UiAlertDialogTrigger,
  AlertDialogBackdrop as UiAlertDialogBackdrop,
  AlertDialogContent as UiAlertDialogContent,
  AlertDialogTitle as UiAlertDialogTitle,
  AlertDialogClose as UiAlertDialogClose,
  AlertDialogShortcut as UiAlertDialogShortcut,
} from "@ui-sdk/react/alert-dialog";
import { X } from "lucide-react";
import type { ComponentProps } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import styles from "./alert-dialog.module.css";

export type AlertDialogProps = ComponentProps<typeof UiAlertDialog>;

export function AlertDialog(props: AlertDialogProps) {
  return <UiAlertDialog {...props} />;
}

export type AlertDialogTriggerProps = Omit<
  ComponentProps<typeof UiAlertDialogTrigger>,
  "className"
> & { className?: string };

export function AlertDialogTrigger({
  className,
  ...props
}: AlertDialogTriggerProps) {
  return (
    <UiAlertDialogTrigger
      {...props}
      className={cx(styles.trigger, className)}
    />
  );
}

export type AlertDialogBackdropProps = Omit<
  ComponentProps<typeof UiAlertDialogBackdrop>,
  "className"
> & { className?: string };

export function AlertDialogBackdrop({
  className,
  ...props
}: AlertDialogBackdropProps) {
  return (
    <UiAlertDialogBackdrop
      {...props}
      className={cx(styles.backdrop, className)}
    />
  );
}

export type AlertDialogContentProps = Omit<
  ComponentProps<typeof UiAlertDialogContent>,
  "className"
> & { className?: string };

export function AlertDialogContent({
  className,
  ...props
}: AlertDialogContentProps) {
  return (
    <UiAlertDialogContent
      {...props}
      className={cx(styles.content, className)}
    />
  );
}

export type AlertDialogTitleProps = Omit<
  ComponentProps<typeof UiAlertDialogTitle>,
  "className"
> & { className?: string };

export function AlertDialogTitle({
  className,
  ...props
}: AlertDialogTitleProps) {
  return (
    <UiAlertDialogTitle {...props} className={cx(styles.title, className)} />
  );
}

export {
  AlertDialogHeader,
  type AlertDialogHeaderProps,
} from "./alert-dialog-header";

export {
  AlertDialogDescription,
  type AlertDialogDescriptionProps,
} from "./alert-dialog-description";

export type AlertDialogCloseProps = Omit<
  ComponentProps<typeof UiAlertDialogClose>,
  "className"
> & { className?: string };

export function AlertDialogClose({
  className,
  children,
  ...props
}: AlertDialogCloseProps) {
  const t = useTranslations();
  const iconOnly = children == null;
  return (
    <UiAlertDialogClose
      aria-label={iconOnly ? t("ui.primitives.alertDialog.close") : undefined}
      {...props}
      className={cx(styles.close, className)}
      data-icon-only={iconOnly ? "" : undefined}
    >
      {children ?? <Icon icon={X} />}
    </UiAlertDialogClose>
  );
}

export type AlertDialogShortcutProps = Omit<
  ComponentProps<typeof UiAlertDialogShortcut>,
  "className"
> & { className?: string };

export function AlertDialogShortcut({
  className,
  ...props
}: AlertDialogShortcutProps) {
  return (
    <UiAlertDialogShortcut
      {...props}
      className={cx(styles.shortcut, className)}
    />
  );
}
