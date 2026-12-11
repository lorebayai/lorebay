"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { assetUrl } from "../../../brand/asset-url";
import type { ImportedAsset } from "../../../imported-asset";
import { Button, type ButtonProps } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./oauth-buttons.module.css";

export type SignInProviderLogo =
  ImportedAsset | { light: ImportedAsset; dark: ImportedAsset };

/** One OIDC provider from the server's sign-in methods. */
export type SignInProvider = {
  id: string;
  name: string;
  logo: SignInProviderLogo;
};

export type OAuthButtonsProps = PartProps<"div">;
export type OAuthButtonProps = Omit<
  ButtonProps,
  "variant" | "size" | "leadingIcon" | "trailingIcon"
> & {
  /** Without a logo, the button carries the provider's name alone. */
  provider: Omit<SignInProvider, "logo"> & { logo?: SignInProviderLogo };
};

export function OAuthButtons({
  render,
  className,
  ...props
}: OAuthButtonsProps) {
  const own = { className: partClassName(styles.buttons, className) };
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

export function SignInProviderMark({
  logo,
  className,
}: {
  logo: SignInProviderLogo;
  className?: string;
}) {
  if (typeof logo !== "string" && "light" in logo) {
    return (
      <>
        <img
          className={cx(styles.mark, styles.light, className)}
          src={assetUrl(logo.light)}
          alt=""
          width={20}
          height={20}
        />
        <img
          className={cx(styles.mark, styles.dark, className)}
          src={assetUrl(logo.dark)}
          alt=""
          width={20}
          height={20}
        />
      </>
    );
  }

  return (
    <img
      className={cx(styles.mark, className)}
      src={assetUrl(logo)}
      alt=""
      width={20}
      height={20}
    />
  );
}

export function OAuthButton({
  provider,
  className,
  children,
  ...props
}: OAuthButtonProps) {
  return (
    <Button
      {...props}
      className={cx(styles.button, className)}
      variant="secondary"
      size="lg"
    >
      {(state) => (
        <span className={styles.label}>
          {provider.logo && <SignInProviderMark logo={provider.logo} />}
          <span ref={provider.logo ? centerProviderLabel : undefined}>
            {typeof children === "function" ? children(state) : children}
          </span>
        </span>
      )}
    </Button>
  );
}
