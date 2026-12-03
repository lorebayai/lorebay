"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  TokenInput as UiTokenInput,
  TokenInputEditor as UiTokenInputEditor,
  TokenInputToken as UiTokenInputToken,
  TokenInputTokenRemove as UiTokenInputTokenRemove,
  type Token,
} from "@ui-sdk/react/token-input";
import { X } from "lucide-react";
import type { ComponentProps } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { partClassName } from "../../styles/part-class-name";
import { focusOriginProps } from "../input/focus-origin";
import styles from "./token-input.module.css";

export type TokenInputProps = ComponentProps<typeof UiTokenInput> & {
  className?: string;
  variant?: "default" | "phone";
};

function renderPill(token: Token) {
  return <TokenInputToken>{token.label}</TokenInputToken>;
}

export function TokenInput({
  className,
  variant = "default",
  tokenDeletion = "select",
  submitShortcut = "mod+enter",
  renderToken = renderPill,
  children,
  ...props
}: TokenInputProps) {
  return (
    <UiTokenInput
      {...props}
      tokenDeletion={tokenDeletion}
      submitShortcut={submitShortcut}
      renderToken={renderToken}
    >
      <div
        {...focusOriginProps}
        className={cx(styles.root, className)}
        data-variant={variant}
      >
        {children}
      </div>
    </UiTokenInput>
  );
}

export type TokenInputEditorProps = Omit<
  ComponentProps<typeof UiTokenInputEditor>,
  "className"
> & { className?: string };

export function TokenInputEditor({
  className,
  ...props
}: TokenInputEditorProps) {
  return (
    <UiTokenInputEditor {...props} className={cx(styles.editor, className)} />
  );
}

export type TokenInputTokenProps = Omit<
  ComponentProps<typeof UiTokenInputToken>,
  "className"
> & { className?: string };

export function TokenInputToken({ className, ...props }: TokenInputTokenProps) {
  return (
    <UiTokenInputToken {...props} className={cx(styles.token, className)} />
  );
}

export type TokenInputTokenRemoveProps = Omit<
  ComponentProps<typeof UiTokenInputTokenRemove>,
  "className"
> & { className?: string };

export function TokenInputTokenRemove({
  className,
  children = <Icon icon={X} />,
  ...props
}: TokenInputTokenRemoveProps) {
  return (
    <UiTokenInputTokenRemove
      {...props}
      className={cx(styles.remove, className)}
    >
      {children}
    </UiTokenInputTokenRemove>
  );
}

export type TokenInputFooterProps = PartProps<"div">;

export function TokenInputFooter({
  className,
  render,
  ...props
}: TokenInputFooterProps) {
  return renderElement(
    "div",
    mergeProps({ className: partClassName(styles.footer, className) }, props),
    render,
  );
}
