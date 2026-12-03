import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import styles from "./badge.module.css";
export type BadgeProps = PartProps<"span"> & {
  /** Positive whole counts are shown up to 99+. Totals show the full number, including zero. */
  count?: number;
  variant?: "count" | "total" | "dot" | "new";
  size?: "sm" | "md";
  /** Use a positioned, named host. On phones, `container: badge-host / inline-size` keeps the pill inside the tab. */
  placement?: "inline" | "rail" | "phone";
};
export function Badge({
  variant = "count",
  size = "md",
  placement = "inline",
  count,
  children,
  render,
  className,
  ...props
}: BadgeProps) {
  const value = count ?? children;
  const isCount = variant === "count" || variant === "new";
  if (
    variant !== "dot" &&
    (value == null ||
      (typeof value === "number" &&
        (!Number.isInteger(value) || value < 0 || (isCount && value === 0))))
  ) {
    return null;
  }

  const label =
    isCount && typeof value === "number" && value > 99 ? "99+" : value;
  const own = {
    className: partClassName(styles.badge, className),
    "data-variant": variant,
    "data-size": size,
    "data-placement": placement,
    "aria-hidden": variant === "dot" || placement !== "inline" || undefined,
    children:
      variant === "dot"
        ? undefined
        : (state: object) => (
            <span>{typeof label === "function" ? label(state) : label}</span>
          ),
  };
  return renderElement("span", mergeProps(own, props), render);
}
