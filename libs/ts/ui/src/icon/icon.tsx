import {
  ArrowLeft,
  ArrowRight,
  ChevronLeft,
  ChevronRight,
  type LucideIcon,
} from "lucide-react";
import { cx } from "../styles/cx";
import styles from "./icon.module.css";

const directional = new Set<LucideIcon>([
  ArrowLeft,
  ArrowRight,
  ChevronLeft,
  ChevronRight,
]);

export interface IconProps {
  icon: LucideIcon;
  size?: "sm" | "md";
  label?: string;
  mirrored?: boolean;
  className?: string;
}

export function Icon({
  icon,
  size = "sm",
  label,
  mirrored,
  className,
}: IconProps) {
  const Glyph = icon;

  return (
    <Glyph
      className={cx(styles.icon, className)}
      data-size={size}
      data-mirrored={(mirrored ?? directional.has(icon)) || undefined}
      strokeWidth={1.75}
      color="currentColor"
      aria-hidden={label ? undefined : true}
      role={label ? "img" : undefined}
      aria-label={label}
    />
  );
}
