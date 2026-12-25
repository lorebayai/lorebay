import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { KeyRound, LogIn } from "lucide-react";
import type { Translate } from "../../../../messages";
import type { SignInProvider } from "../../../blocks/auth/oauth-buttons";
import { VendorMark } from "../../../brand/vendor-mark";
import { Icon } from "../../../icon";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./provider-mark.module.css";

export type SignInMethod =
  { kind: "password" } | { kind: "provider"; provider: SignInProvider };

export function signInMethodLabel(method: SignInMethod, t: Translate): string {
  return method.kind === "password"
    ? t("ui.account.providerMark.password")
    : method.provider.name;
}

export type ProviderMarkProps = Omit<PartProps<"span">, "children"> & {
  method: SignInMethod;
  size?: "sm" | "md";
  /** Hide the mark from assistive technology when an adjacent label names it. */
  decorative?: boolean;
};

export function ProviderMark({
  method,
  size = "md",
  decorative = false,
  className,
  render,
  ...props
}: ProviderMarkProps) {
  const t = useTranslations();
  const own = {
    className: partClassName(styles.mark, className),
    "data-size": size,
    "data-variant":
      method.kind === "password" ? "password" : method.provider.id,
    role: decorative ? undefined : "img",
    "aria-label": decorative ? undefined : signInMethodLabel(method, t),
    "aria-hidden": decorative || undefined,
    children:
      method.kind === "password" ? (
        <Icon icon={KeyRound} />
      ) : (
        <VendorMark
          vendor={method.provider.id}
          kind="provider"
          fallback={<Icon icon={LogIn} />}
        />
      ),
  };

  return renderElement("span", mergeProps(own, props), render);
}

export type ProviderMarkChipProps = Omit<PartProps<"span">, "children"> & {
  method: SignInMethod;
};

export function ProviderMarkChip({
  method,
  className,
  render,
  ...props
}: ProviderMarkChipProps) {
  const t = useTranslations();
  const own = {
    className: partClassName(styles.chip, className),
    children: (
      <>
        <ProviderMark method={method} size="sm" decorative />
        <span>{signInMethodLabel(method, t)}</span>
      </>
    ),
  };

  return renderElement("span", mergeProps(own, props), render);
}
