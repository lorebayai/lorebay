import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../icon";
import { partClassName } from "../../styles/part-class-name";
import styles from "./tray.module.css";

export type TrayProps = PartProps<"section">;

export function Tray({ render, className, ...props }: TrayProps) {
  return renderElement(
    "section",
    mergeProps({ className: partClassName(styles.tray, className) }, props),
    render,
  );
}

export type TrayHeaderProps = Omit<PartProps<"header">, "children"> & {
  icon?: LucideIcon;
  /** A mark that isn't a Lucide icon, in the icon's place. */
  mark?: ReactNode;
  heading: ReactNode;
  actions?: ReactNode;
  fullWidthPhoneAction?: boolean;
};

export function TrayHeader({
  render,
  className,
  icon,
  mark,
  heading,
  actions,
  fullWidthPhoneAction,
  ...props
}: TrayHeaderProps) {
  return renderElement(
    "header",
    mergeProps(
      {
        className: partClassName(styles.header, className),
        "data-phone-action": fullWidthPhoneAction || undefined,
        children: (
          <>
            {icon && <Icon icon={icon} className={styles.icon} />}
            {mark}
            <div className={styles.heading}>{heading}</div>
            {actions && <div className={styles.actions}>{actions}</div>}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
