"use client";

import {
  Avatar as UiAvatar,
  AvatarImage as UiAvatarImage,
  AvatarFallback as UiAvatarFallback,
} from "@ui-sdk/react/avatar";
import { mergeProps } from "@ui-sdk/react/primitive";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import styles from "./avatar.module.css";
export type AvatarProps = Omit<ComponentProps<typeof UiAvatar>, "className"> & {
  className?: string;
  size?: "xs" | "sm" | "md" | "lg" | "profile";
  variant?: "default" | "hollow" | "pale";
};
export function Avatar({
  className,
  size = "md",
  variant = "default",
  ...props
}: AvatarProps) {
  return (
    <UiAvatar
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.avatar, className)}
      data-size={size}
      data-variant={variant}
    />
  );
}
export type AvatarImageProps = Omit<
  ComponentProps<typeof UiAvatarImage>,
  "className"
> & { className?: string };
export function AvatarImage({ className, ...props }: AvatarImageProps) {
  return <UiAvatarImage {...props} className={cx(styles.image, className)} />;
}
export type AvatarFallbackProps = Omit<
  ComponentProps<typeof UiAvatarFallback>,
  "className"
> & { className?: string };
export function AvatarFallback({ className, ...props }: AvatarFallbackProps) {
  return (
    <UiAvatarFallback {...props} className={cx(styles.fallback, className)} />
  );
}
