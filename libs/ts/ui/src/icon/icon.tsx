import type { LucideIcon } from "lucide-react";
import { cx } from "../styles/cx";
import styles from "./icon.module.css";

export interface IconProps {
  icon: LucideIcon;
  size?: "sm" | "md";
  label?: string;
  className?: string;
}

export function Icon({
  icon: Glyph,
  size = "sm",
  label,
  className,
}: IconProps) {
  return (
    <Glyph
      className={cx(styles.icon, className)}
      data-size={size}
      strokeWidth={1.75}
      color="currentColor"
      aria-hidden={label ? undefined : true}
      role={label ? "img" : undefined}
      aria-label={label}
    />
  );
}
