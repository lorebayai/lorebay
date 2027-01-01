"use client";

import { useTranslations } from "#translator";
import {
  PasswordInput as UiPasswordInput,
  PasswordInputControl as UiPasswordInputControl,
  PasswordInputToggle as UiPasswordInputToggle,
} from "@ui-sdk/react/password-input";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import { focusOriginProps } from "../input/focus-origin";
import styles from "./password-input.module.css";
import { Eye, EyeOff } from "lucide-react";
import { mergeProps, renderElement } from "@ui-sdk/react/primitive";
import { Icon } from "../../icon";
export type PasswordInputProps = Omit<
  ComponentProps<typeof UiPasswordInput>,
  "className"
> & { className?: string; size?: "md" | "answer" };

export function PasswordInput({
  className,
  size = "md",
  ...props
}: PasswordInputProps) {
  return (
    <UiPasswordInput
      {...mergeProps(focusOriginProps, props)}
      className={cx(styles.root, className)}
      data-size={size}
    />
  );
}

export type PasswordInputControlProps = Omit<
  ComponentProps<typeof UiPasswordInputControl>,
  "className"
> & { className?: string };

export function PasswordInputControl({
  className,
  ...props
}: PasswordInputControlProps) {
  return (
    <UiPasswordInputControl
      {...mergeProps(focusOriginProps, props)}
      className={cx(styles.control, className)}
    />
  );
}

export type PasswordInputToggleProps = Omit<
  ComponentProps<typeof UiPasswordInputToggle>,
  "className"
> & { className?: string };

export function PasswordInputToggle({
  className,
  children,
  render,
  ...props
}: PasswordInputToggleProps) {
  const t = useTranslations();
  return (
    <UiPasswordInputToggle
      {...props}
      className={cx(styles.toggle, className)}
      render={(partProps, state) =>
        renderElement(
          "button",
          mergeProps(
            {
              "aria-label": t(
                state.visible
                  ? "ui.primitives.passwordInput.hide"
                  : "ui.primitives.passwordInput.show",
              ),
            },
            partProps,
          ),
          render,
          state,
        )
      }
    >
      {(state) =>
        children === undefined ? (
          <Icon icon={state.visible ? EyeOff : Eye} />
        ) : typeof children === "function" ? (
          children(state)
        ) : (
          children
        )
      }
    </UiPasswordInputToggle>
  );
}
