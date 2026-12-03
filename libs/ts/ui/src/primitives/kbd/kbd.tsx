import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import { VisuallyHidden } from "../visually-hidden";
import styles from "./kbd.module.css";

export type KbdProps = PartProps<"kbd"> & {
  /** Spoken text for symbols or joined keys that need a different reading. */
  label?: string;
  variant?: "default" | "tooltip";
  pressed?: boolean;
  hideOnTouch?: boolean;
};

export function Kbd({
  children,
  className,
  render,
  label,
  variant = "default",
  pressed = false,
  hideOnTouch = false,
  ...props
}: KbdProps) {
  const content = typeof children === "function" ? children({}) : children;
  const own = {
    className: partClassName(styles.cap, className),
    "data-variant": variant,
    "data-command": content === "⌘" ? "" : undefined,
    "data-pressed": pressed ? "" : undefined,
    "data-hide-on-touch": hideOnTouch ? "" : undefined,
    children: label ? (
      <>
        <span aria-hidden="true">{content}</span>
        <VisuallyHidden>{label}</VisuallyHidden>
      </>
    ) : (
      content
    ),
  };
  return renderElement("kbd", mergeProps(own, props), render);
}
