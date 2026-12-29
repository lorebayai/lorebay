"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronDown } from "lucide-react";
import { Children } from "react";
import { VendorMark } from "../../../brand/vendor-mark";
import { findProvider } from "../../../brand/vendor-mark/vendors";
import { Icon } from "../../../icon";
import { Button, type ButtonProps } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./oauth-buttons.module.css";

/** One OIDC provider from the server's sign-in methods. */
export type SignInProvider = {
  id: string;
  name: string;
};

export type OAuthButtonsProps = PartProps<"div"> & {
  /** Number of providers shown before collapsing extras into a native disclosure. */
  visibleLimit?: number;
  foldLabel?: string;
  defaultFoldOpen?: boolean;
};
export type OAuthButtonProps = Omit<
  ButtonProps,
  "variant" | "size" | "leadingIcon" | "trailingIcon"
> & {
  /** A provider with no known mark shows its name alone. */
  provider: SignInProvider;
};

export function OAuthButtons({
  render,
  className,
  visibleLimit,
  foldLabel,
  defaultFoldOpen,
  children,
  ...props
}: OAuthButtonsProps) {
  const items =
    typeof children === "function" ? [] : Children.toArray(children);
  const folded =
    typeof children !== "function" &&
    visibleLimit !== undefined &&
    foldLabel &&
    items.length > visibleLimit;
  const content = folded ? (
    <>
      {items.slice(0, visibleLimit)}
      <details className={styles.fold} open={defaultFoldOpen || undefined}>
        <summary className={styles.foldSummary}>
          <span>{foldLabel}</span>
          <Icon icon={ChevronDown} className={styles.foldIcon} />
        </summary>
        <div className={styles.foldList}>{items.slice(visibleLimit)}</div>
      </details>
    </>
  ) : (
    children
  );
  const own = {
    className: partClassName(styles.buttons, className),
    children: content,
  };
  return renderElement("div", mergeProps(own, props), render);
}

function centerProviderLabel(label: HTMLSpanElement | null) {
  const group = label?.parentElement;
  if (!label || !group) return;

  const textRange = label.ownerDocument.createRange();
  const fonts = label.ownerDocument.fonts;

  const update = () => {
    // Wrapped line boxes can occupy less width than their flex item.
    textRange.selectNodeContents(label);
    const unusedWidth =
      label.getBoundingClientRect().width -
      textRange.getBoundingClientRect().width;
    group.style.setProperty(
      "--provider-label-offset",
      `${String(Math.max(0, unusedWidth / 2))}px`,
    );
  };

  const resize = new ResizeObserver(update);
  resize.observe(label);
  const content = new MutationObserver(update);
  content.observe(label, {
    subtree: true,
    childList: true,
    characterData: true,
  });
  fonts.addEventListener("loadingdone", update);
  update();

  return () => {
    resize.disconnect();
    content.disconnect();
    fonts.removeEventListener("loadingdone", update);
  };
}

export function OAuthButton({
  provider,
  className,
  children,
  ...props
}: OAuthButtonProps) {
  const marked = findProvider(provider.id) !== undefined;

  return (
    <Button
      {...props}
      className={cx(styles.button, className)}
      variant="secondary"
      size="lg"
    >
      {(state) => (
        <span className={styles.label}>
          {marked && (
            <VendorMark
              vendor={provider.id}
              kind="provider"
              className={styles.mark}
            />
          )}
          <span ref={marked ? centerProviderLabel : undefined}>
            {typeof children === "function" ? children(state) : children}
          </span>
        </span>
      )}
    </Button>
  );
}
