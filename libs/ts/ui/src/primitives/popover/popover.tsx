"use client";

import {
  Popover as UiPopover,
  PopoverTrigger as UiPopoverTrigger,
  PopoverContent as UiPopoverContent,
  PopoverTitle as UiPopoverTitle,
  PopoverDescription as UiPopoverDescription,
  PopoverClose as UiPopoverClose,
} from "@ui-sdk/react/popover";
import { createContext, type ComponentProps, useContext } from "react";
import { cx } from "../../styles/cx";
import sheetStyles from "../sheet-motion/sheet-motion.module.css";
import {
  defaultSheetMotion,
  useSheetMotion,
} from "../sheet-motion/use-sheet-motion";
import styles from "./popover.module.css";

export type PopoverProps = ComponentProps<typeof UiPopover>;

const PopoverMotion = createContext(defaultSheetMotion);

export function Popover({ presentation = "auto", ...props }: PopoverProps) {
  const { motion, handleOpenChange, handleOpenChangeComplete } =
    useSheetMotion(props);

  return (
    <PopoverMotion.Provider value={motion}>
      <UiPopover
        {...props}
        presentation={presentation}
        onOpenChange={handleOpenChange}
        onOpenChangeComplete={handleOpenChangeComplete}
      />
    </PopoverMotion.Provider>
  );
}

export type PopoverTriggerProps = Omit<
  ComponentProps<typeof UiPopoverTrigger>,
  "className"
> & { className?: string };

export function PopoverTrigger({ className, ...props }: PopoverTriggerProps) {
  return (
    <UiPopoverTrigger {...props} className={cx(styles.trigger, className)} />
  );
}

export type PopoverContentProps = Omit<
  ComponentProps<typeof UiPopoverContent>,
  "className"
> & { className?: string };

export function PopoverContent({
  className,
  align = "start",
  ...props
}: PopoverContentProps) {
  const { byKeyboard, fade } = useContext(PopoverMotion);

  return (
    <UiPopoverContent
      {...props}
      align={align}
      className={cx(styles.content, sheetStyles.content, className)}
      data-instant={byKeyboard || undefined}
      data-sheet-fade={fade || undefined}
    />
  );
}

export type PopoverTitleProps = Omit<
  ComponentProps<typeof UiPopoverTitle>,
  "className"
> & { className?: string };

export function PopoverTitle({ className, ...props }: PopoverTitleProps) {
  return <UiPopoverTitle {...props} className={cx(styles.title, className)} />;
}

export type PopoverDescriptionProps = Omit<
  ComponentProps<typeof UiPopoverDescription>,
  "className"
> & { className?: string };

export function PopoverDescription({
  className,
  ...props
}: PopoverDescriptionProps) {
  return (
    <UiPopoverDescription
      {...props}
      className={cx(styles.description, className)}
    />
  );
}

export type PopoverCloseProps = Omit<
  ComponentProps<typeof UiPopoverClose>,
  "className"
> & { className?: string };

export function PopoverClose({ className, ...props }: PopoverCloseProps) {
  return <UiPopoverClose {...props} className={cx(styles.close, className)} />;
}
