"use client";

import { useTranslations } from "#translator";
import { mergeProps } from "@ui-sdk/react/primitive";
import {
  Drawer as UiDrawer,
  DrawerTrigger as UiDrawerTrigger,
  DrawerBackdrop as UiDrawerBackdrop,
  DrawerContent as UiDrawerContent,
  DrawerHandle as UiDrawerHandle,
  DrawerTitle as UiDrawerTitle,
  DrawerDescription as UiDrawerDescription,
  DrawerClose as UiDrawerClose,
  DrawerShortcut as UiDrawerShortcut,
  DrawerOutlet as UiDrawerOutlet,
} from "@ui-sdk/react/drawer";
import { X } from "lucide-react";
import {
  createContext,
  useContext,
  useState,
  type ComponentProps,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { useOverflowProps } from "../../styles/overflow";
import {
  createSheetParts,
  useSheetPartRef,
  type SheetParts,
} from "../sheet-motion/sheet-parts";
import sheetStyles from "../sheet-motion/sheet-motion.module.css";
import { useSheetMotion } from "../sheet-motion/use-sheet-motion";
import styles from "./drawer.module.css";
import { usePrefersReducedMotion } from "./use-prefers-reduced-motion";

export type DrawerProps = Omit<ComponentProps<typeof UiDrawer>, "side"> & {
  side?: "start" | "end" | "bottom";
};

const DrawerSheet = createContext<{ fade: boolean; parts: SheetParts } | null>(
  null,
);

export function Drawer({
  side = "start",
  driver = "auto",
  ...props
}: DrawerProps) {
  const reducedMotion = usePrefersReducedMotion();
  const { motion, handleOpenChange, handleOpenChangeComplete } =
    useSheetMotion(props);
  const [parts] = useState(() => createSheetParts("drawer"));
  return (
    <DrawerSheet.Provider value={{ fade: motion.fade, parts }}>
      <UiDrawer
        {...props}
        side={side}
        // ui-sdk's scroll-snap driver slides under the system's reduced-motion setting.
        driver={driver === "auto" && reducedMotion ? "pointer" : driver}
        onOpenChange={handleOpenChange}
        onOpenChangeComplete={handleOpenChangeComplete}
      />
    </DrawerSheet.Provider>
  );
}

export type DrawerTriggerProps = Omit<
  ComponentProps<typeof UiDrawerTrigger>,
  "className"
> & { className?: string };

export function DrawerTrigger({ className, ...props }: DrawerTriggerProps) {
  return (
    <UiDrawerTrigger {...props} className={cx(styles.trigger, className)} />
  );
}

export type DrawerBackdropProps = Omit<
  ComponentProps<typeof UiDrawerBackdrop>,
  "className"
> & { className?: string };

export function DrawerBackdrop({ className, ...props }: DrawerBackdropProps) {
  return (
    <DrawerMotionBackdrop
      {...props}
      className={cx(styles.backdrop, className)}
    />
  );
}

export function DrawerMotionBackdrop({
  className,
  ref,
  ...props
}: DrawerBackdropProps) {
  const sheet = useContext(DrawerSheet);
  const backdropRef = useSheetPartRef(ref, sheet?.parts.bindBackdrop);
  return (
    <UiDrawerBackdrop
      {...props}
      ref={backdropRef}
      className={cx(sheetStyles.backdrop, className)}
    />
  );
}

export type DrawerContentProps = Omit<
  ComponentProps<typeof UiDrawerContent>,
  "className"
> & { className?: string; layout?: "scroll" | "contained" };

export function DrawerContent({
  className,
  layout,
  ...props
}: DrawerContentProps) {
  return (
    <DrawerMotionContent
      {...props}
      className={cx(styles.content, className)}
      data-layout={layout}
    />
  );
}

export function DrawerMotionContent({
  className,
  ref,
  ...props
}: Omit<DrawerContentProps, "layout">) {
  const sheet = useContext(DrawerSheet);
  const contentRef = useSheetPartRef(ref, sheet?.parts.bindContent);
  return (
    <UiDrawerContent
      {...props}
      ref={contentRef}
      className={cx(sheetStyles.pointerContent, className)}
      data-sheet-fade={sheet?.fade || undefined}
    />
  );
}

export type DrawerHandleProps = Omit<
  ComponentProps<typeof UiDrawerHandle>,
  "className"
> & { className?: string };

export function DrawerHandle({ className, ...props }: DrawerHandleProps) {
  return (
    <UiDrawerHandle
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.handle, className)}
    />
  );
}

export type DrawerTitleProps = Omit<
  ComponentProps<typeof UiDrawerTitle>,
  "className"
> & { className?: string; inlineActions?: boolean };

export function DrawerTitle({
  className,
  inlineActions,
  ...props
}: DrawerTitleProps) {
  return (
    <UiDrawerTitle
      {...props}
      className={cx(styles.title, className)}
      data-inline-actions={inlineActions || undefined}
    />
  );
}

export type DrawerDescriptionProps = Omit<
  ComponentProps<typeof UiDrawerDescription>,
  "className"
> & { className?: string };

export function DrawerDescription({
  className,
  ...props
}: DrawerDescriptionProps) {
  const overflow = useOverflowProps();
  return (
    <UiDrawerDescription
      {...mergeProps(nativeFocusOriginProps, overflow, props)}
      className={cx(styles.description, className)}
    />
  );
}

export type DrawerCloseProps = Omit<
  ComponentProps<typeof UiDrawerClose>,
  "className"
> & { className?: string };

export function DrawerClose({
  className,
  children,
  ...props
}: DrawerCloseProps) {
  const t = useTranslations();
  const iconOnly = children == null;
  return (
    <UiDrawerClose
      aria-label={iconOnly ? t("ui.primitives.drawer.close") : undefined}
      {...props}
      className={cx(styles.close, className)}
      data-icon-only={iconOnly ? "" : undefined}
    >
      {children ?? <Icon icon={X} />}
    </UiDrawerClose>
  );
}

export type DrawerShortcutProps = Omit<
  ComponentProps<typeof UiDrawerShortcut>,
  "className"
> & { className?: string };

export function DrawerShortcut({ className, ...props }: DrawerShortcutProps) {
  return (
    <UiDrawerShortcut {...props} className={cx(styles.shortcut, className)} />
  );
}

export type DrawerOutletProps = Omit<
  ComponentProps<typeof UiDrawerOutlet>,
  "className"
> & { className?: string };

export function DrawerOutlet({ className, ...props }: DrawerOutletProps) {
  return <UiDrawerOutlet {...props} className={cx(styles.outlet, className)} />;
}
