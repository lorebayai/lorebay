"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  cloneElement,
  createContext,
  type ReactElement,
  type ReactNode,
} from "react";
import { Logo } from "../../../brand/logo";
import { Mark } from "../../../brand/mark";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./sidebar.module.css";

type SidebarLayout = "auto" | "full" | "shell";

export const SidebarLayoutContext = createContext<SidebarLayout>("full");

export type SidebarProps = PartProps<"nav"> & {
  layout?: SidebarLayout;
  appearance?: "settings-index";
  home?: ReactElement;
  header?: ReactNode;
  footer?: ReactNode;
  children: ReactNode;
};

export function Sidebar({
  layout = "auto",
  appearance,
  home,
  header,
  footer,
  children,
  render,
  className,
  ...props
}: SidebarProps) {
  const own = {
    className: partClassName(styles.sidebar, className),
    "data-layout": layout,
    "data-appearance": appearance,
    children: (
      <SidebarLayoutContext value={layout}>
        {home && (
          <div className={styles.home}>
            {cloneElement(
              home,
              undefined,
              <>
                <span className={styles.logo}>
                  <Logo />
                </span>
                <span className={styles.mark}>
                  <Mark />
                </span>
              </>,
            )}
          </div>
        )}
        {header}
        <ul className={styles.items}>{children}</ul>
        {footer != null && <div className={styles.footer}>{footer}</div>}
      </SidebarLayoutContext>
    ),
  };

  return renderElement("nav", mergeProps(own, props), render);
}
