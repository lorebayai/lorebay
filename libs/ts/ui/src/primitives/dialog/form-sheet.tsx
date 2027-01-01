"use client";

import { useTranslations } from "#translator";
import {
  DrawerClose,
  DrawerDescription,
  DrawerTitle,
} from "@ui-sdk/react/drawer";
import { X } from "lucide-react";
import {
  useState,
  type ComponentProps,
  type CSSProperties,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import {
  Drawer,
  DrawerMotionBackdrop,
  DrawerMotionContent,
} from "../drawer/drawer";
import { prefersReducedMotion } from "../sheet-motion/use-sheet-motion";
import { DialogHeader } from "./dialog-header";
import styles from "./dialog.module.css";

export function PointerSheet({
  onClose,
  ...props
}: PointerSheetSurfaceProps & { onClose?: () => void }) {
  const [open, setOpen] = useState(true);
  return (
    <Drawer
      open={open}
      side="bottom"
      driver="pointer"
      dismissible={Boolean(onClose)}
      onOpenChange={(nextOpen, details) => {
        if (nextOpen || !onClose) return;
        if (details.reason === "swipe" || !prefersReducedMotion()) onClose();
        else setOpen(false);
      }}
      onOpenChangeComplete={(nextOpen) => {
        if (!nextOpen && !open) onClose?.();
      }}
    >
      <PointerSheetSurface {...props} initialFocus="content" />
    </Drawer>
  );
}

type PointerSheetSurfaceProps = Omit<
  ComponentProps<typeof DrawerMotionContent>,
  "className" | "onClose"
> & {
  className?: string;
  instantReducedMotion?: boolean;
};

export function PointerSheetSurface({
  className,
  initialFocus = "content",
  instantReducedMotion,
  ...props
}: PointerSheetSurfaceProps) {
  return (
    <>
      <DrawerMotionBackdrop
        className={styles.backdrop}
        data-instant-sheet={instantReducedMotion || undefined}
      />
      <DrawerMotionContent
        {...props}
        className={cx(styles.content, className)}
        data-presentation="sheet"
        data-instant-sheet={instantReducedMotion || undefined}
        initialFocus={initialFocus}
      />
    </>
  );
}

export function PointerSheetTitle({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  return (
    <DrawerTitle className={cx(styles.title, className)}>
      {children}
    </DrawerTitle>
  );
}

export function PointerSheetClose({
  className,
  "aria-label": label,
  disabled,
}: {
  className?: string;
  "aria-label"?: string;
  disabled?: boolean;
}) {
  const t = useTranslations();
  return (
    <DrawerClose
      className={cx(styles.close, className)}
      aria-label={label ?? t("ui.primitives.dialog.close")}
      disabled={disabled}
      data-icon-only=""
    >
      <Icon icon={X} />
    </DrawerClose>
  );
}

export function FormSheet({
  title,
  description,
  className,
  titleClassName,
  closeClassName,
  hideClose,
  style,
  children,
  onClose,
}: {
  title: string;
  description?: ReactNode;
  className?: string;
  titleClassName?: string;
  closeClassName?: string;
  hideClose?: boolean;
  style?: CSSProperties;
  children: ReactNode;
  onClose?: () => void;
}) {
  return (
    <PointerSheet
      className={className}
      data-scroll-body=""
      style={style}
      onClose={onClose}
    >
      <DialogHeader>
        <PointerSheetTitle className={titleClassName}>
          {title}
        </PointerSheetTitle>
        {!hideClose && (
          <PointerSheetClose className={closeClassName} disabled={!onClose} />
        )}
        {description && (
          <DrawerDescription className={styles.description}>
            {description}
          </DrawerDescription>
        )}
      </DialogHeader>
      {children}
    </PointerSheet>
  );
}
