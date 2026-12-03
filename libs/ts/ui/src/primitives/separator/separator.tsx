import { Separator as UiSeparator } from "@ui-sdk/react/separator";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import styles from "./separator.module.css";
export type SeparatorProps = Omit<
  ComponentProps<typeof UiSeparator>,
  "className"
> & { className?: string };
export function Separator({ className, ...props }: SeparatorProps) {
  return <UiSeparator {...props} className={cx(styles.separator, className)} />;
}
