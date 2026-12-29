"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { LucideIcon } from "lucide-react";
import { useContext, type ReactNode } from "react";
import { Icon } from "../../../icon";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { partClassName } from "../../../styles/part-class-name";
import { SidebarLayoutContext } from "../sidebar/sidebar";
import styles from "./sidebar-item.module.css";

export type SidebarItemProps = Omit<PartProps<"a">, "children"> & {
  icon?: LucideIcon;
  current?: boolean;
  trailing?: ReactNode;
  children: string;
};

export function SidebarItem({
  icon,
  current,
  trailing,
  children,
  render,
  className,
  ...props
}: SidebarItemProps) {
  const layout = useContext(SidebarLayoutContext);
  const own = {
    ...nativeFocusOriginProps,
    className: partClassName(styles.link, className),
    "aria-current": current ? "page" : undefined,
    children: (
      <>
        {icon && <Icon icon={icon} size="md" className={styles.icon} />}
        <span className={styles.label}>{children}</span>
        {trailing}
      </>
    ),
  };

  return (
    <li data-layout={layout}>
      <Tooltip type="label" disabled={layout !== "auto"}>
        <TooltipTrigger
          render={(triggerProps) =>
            renderElement("a", mergeProps(triggerProps, own, props), render)
          }
        />
        <TooltipContent
          className={styles.tooltip}
          data-layout={layout}
          side="end"
        >
          {children}
        </TooltipContent>
      </Tooltip>
    </li>
  );
}
