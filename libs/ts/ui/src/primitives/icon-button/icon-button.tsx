"use client";

import { mergeProps } from "@ui-sdk/react/primitive";
import { Button as UiButton } from "@ui-sdk/react/button";
import type { LucideIcon } from "lucide-react";
import type { ComponentProps } from "react";
import { Icon } from "../../icon";
import type { ButtonProps } from "../button";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import styles from "./icon-button.module.css";

export type IconButtonProps = Omit<
  ComponentProps<typeof UiButton>,
  "className"
> & {
  className?: string;
  icon: LucideIcon;
  label: string;
  variant?: "ghost" | "secondary";
  size?: Extract<ButtonProps["size"], "sm" | "md" | "touch" | "page-action">;
};

export function IconButton({
  icon,
  label,
  className,
  variant = "ghost",
  size = "md",
  children,
  ...props
}: IconButtonProps) {
  return (
    <UiButton
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.iconButton, className)}
      aria-label={label}
      data-variant={variant}
      data-size={size}
    >
      {children === undefined ? <Icon icon={icon} /> : children}
    </UiButton>
  );
}
