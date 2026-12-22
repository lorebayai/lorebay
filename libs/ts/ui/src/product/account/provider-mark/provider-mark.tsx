import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { KeyRound, LogIn } from "lucide-react";
import {
  SignInProviderMark,
  type SignInProvider,
  type SignInProviderLogo,
} from "../../../blocks/auth/oauth-buttons";
import { Icon } from "../../../icon";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./provider-mark.module.css";

export type SignInMethod =
  | { kind: "password" }
  | {
      kind: "provider";
      provider: Omit<SignInProvider, "logo"> & { logo?: SignInProviderLogo };
    };

export function signInMethodLabel(method: SignInMethod): string {
  return method.kind === "password" ? "Password" : method.provider.name;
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
  const own = {
    className: partClassName(styles.mark, className),
    "data-size": size,
    "data-variant":
      method.kind === "password" ? "password" : method.provider.id,
    role: decorative ? undefined : "img",
    "aria-label": decorative ? undefined : signInMethodLabel(method),
    "aria-hidden": decorative || undefined,
    children:
      method.kind === "password" ? (
        <Icon icon={KeyRound} />
      ) : method.provider.logo ? (
        <SignInProviderMark logo={method.provider.logo} />
      ) : (
        <Icon icon={LogIn} />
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
  const own = {
    className: partClassName(styles.chip, className),
    children: (
      <>
        <ProviderMark method={method} size="sm" decorative />
        <span>{signInMethodLabel(method)}</span>
      </>
    ),
  };

  return renderElement("span", mergeProps(own, props), render);
}
