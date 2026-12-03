"use client";

import {
  Menu as UiMenu,
  MenuTrigger as UiMenuTrigger,
  MenuContent as UiMenuContent,
  MenuItem as UiMenuItem,
  MenuCheckboxItem as UiMenuCheckboxItem,
  MenuRadioGroup as UiMenuRadioGroup,
  MenuRadioItem as UiMenuRadioItem,
  MenuItemIndicator as UiMenuItemIndicator,
  MenuGroup as UiMenuGroup,
  MenuGroupLabel as UiMenuGroupLabel,
  MenuSeparator as UiMenuSeparator,
} from "@ui-sdk/react/menu";
import { Check } from "lucide-react";
import { createContext, type ComponentProps, useContext } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import sheetStyles from "../sheet-motion/sheet-motion.module.css";
import {
  defaultSheetMotion,
  useSheetMotion,
} from "../sheet-motion/use-sheet-motion";
import styles from "./menu.module.css";

export type MenuProps = ComponentProps<typeof UiMenu>;

const MenuMotion = createContext(defaultSheetMotion);

export function Menu({ presentation = "auto", ...props }: MenuProps) {
  const { motion, handleOpenChange, handleOpenChangeComplete } =
    useSheetMotion(props);

  return (
    <MenuMotion.Provider value={motion}>
      <UiMenu
        {...props}
        presentation={presentation}
        onOpenChange={handleOpenChange}
        onOpenChangeComplete={handleOpenChangeComplete}
      />
    </MenuMotion.Provider>
  );
}

export type MenuTriggerProps = Omit<
  ComponentProps<typeof UiMenuTrigger>,
  "className"
> & { className?: string };

export function MenuTrigger({ className, ...props }: MenuTriggerProps) {
  return <UiMenuTrigger {...props} className={cx(styles.trigger, className)} />;
}

export type MenuContentProps = Omit<
  ComponentProps<typeof UiMenuContent>,
  "className"
> & {
  className?: string;
  variant?: "actions" | "view" | "compact";
};

export function MenuContent({
  className,
  align = "start",
  variant = "actions",
  sideOffset = variant === "compact" ? undefined : 6,
  ...props
}: MenuContentProps) {
  const { byKeyboard, fade } = useContext(MenuMotion);

  return (
    <UiMenuContent
      {...props}
      align={align}
      sideOffset={sideOffset}
      data-variant={variant}
      data-instant={byKeyboard || undefined}
      data-sheet-fade={fade || undefined}
      className={cx(styles.content, sheetStyles.content, className)}
    />
  );
}

export type MenuItemProps = Omit<
  ComponentProps<typeof UiMenuItem>,
  "className"
> & { className?: string } & { variant?: "default" | "danger" };

export function MenuItem({
  className,
  variant = "default",
  ...props
}: MenuItemProps) {
  return (
    <UiMenuItem
      {...props}
      data-variant={variant}
      className={cx(styles.item, className)}
    />
  );
}

export type MenuCheckboxItemProps = Omit<
  ComponentProps<typeof UiMenuCheckboxItem>,
  "className"
> & { className?: string };

export function MenuCheckboxItem({
  className,
  ...props
}: MenuCheckboxItemProps) {
  return (
    <UiMenuCheckboxItem {...props} className={cx(styles.item, className)} />
  );
}

export type MenuRadioGroupProps = ComponentProps<typeof UiMenuRadioGroup>;

export function MenuRadioGroup(props: MenuRadioGroupProps) {
  return <UiMenuRadioGroup {...props} />;
}

export type MenuRadioItemProps = Omit<
  ComponentProps<typeof UiMenuRadioItem>,
  "className"
> & { className?: string };

export function MenuRadioItem({ className, ...props }: MenuRadioItemProps) {
  return <UiMenuRadioItem {...props} className={cx(styles.item, className)} />;
}

export type MenuItemIndicatorProps = Omit<
  ComponentProps<typeof UiMenuItemIndicator>,
  "className"
> & { className?: string };

export function MenuItemIndicator({
  className,
  children = <Icon icon={Check} />,
  ...props
}: MenuItemIndicatorProps) {
  return (
    <UiMenuItemIndicator {...props} className={cx(styles.indicator, className)}>
      {children}
    </UiMenuItemIndicator>
  );
}

export type MenuGroupProps = Omit<
  ComponentProps<typeof UiMenuGroup>,
  "className"
> & { className?: string };

export function MenuGroup({ className, ...props }: MenuGroupProps) {
  return <UiMenuGroup {...props} className={cx(styles.group, className)} />;
}

export type MenuGroupLabelProps = Omit<
  ComponentProps<typeof UiMenuGroupLabel>,
  "className"
> & { className?: string };

export function MenuGroupLabel({ className, ...props }: MenuGroupLabelProps) {
  return (
    <UiMenuGroupLabel {...props} className={cx(styles.groupLabel, className)} />
  );
}

export type MenuSeparatorProps = Omit<
  ComponentProps<typeof UiMenuSeparator>,
  "className"
> & { className?: string };

export function MenuSeparator({ className, ...props }: MenuSeparatorProps) {
  return (
    <UiMenuSeparator {...props} className={cx(styles.separator, className)} />
  );
}
