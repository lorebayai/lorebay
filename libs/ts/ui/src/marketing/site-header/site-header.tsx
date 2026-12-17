"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { X } from "lucide-react";
import { cloneElement, type ReactElement, type ReactNode } from "react";
import { TopBar } from "../../blocks/shell/top-bar";
import { Logo } from "../../brand/logo";
import { Icon } from "../../icon";
import { DrawerClose, DrawerTitle } from "../../primitives/drawer";
import { IconButton } from "../../primitives/icon-button";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import styles from "./site-header.module.css";

export type SiteHeaderProps = Omit<PartProps<"header">, "children"> & {
  home: ReactElement;
  navigationLabel: string;
  menuLabel: string;
  closeLabel?: string;
  children: ReactNode;
  actions?: ReactNode;
  mainAction?: ReactNode;
  navigationOpen?: boolean;
  defaultNavigationOpen?: boolean;
  onNavigationOpenChange?: (open: boolean) => void;
};

export function SiteHeader({
  home,
  navigationLabel,
  menuLabel,
  closeLabel = "Close menu",
  children,
  actions,
  mainAction,
  className,
  ...props
}: SiteHeaderProps) {
  const hasActions = actions != null && typeof actions !== "boolean";
  const hasMainAction = mainAction != null && typeof mainAction !== "boolean";
  const homeLink = (
    <span className={styles.home}>
      {cloneElement(home, undefined, <Logo />)}
    </span>
  );

  return (
    <TopBar
      {...props}
      className={partClassName(styles.header, className)}
      start={homeLink}
      end={
        <>
          <nav aria-label={navigationLabel} className={styles.bar}>
            <ul role="list" data-site-header-links="bar">
              {children}
            </ul>
          </nav>
          {hasActions && <div className={styles.actions}>{actions}</div>}
          {mainAction}
        </>
      }
      navigation={
        <div className={styles.drawer}>
          <div className={styles.drawerHeader}>
            {homeLink}
            <DrawerClose
              className={styles.drawerClose}
              render={<IconButton icon={X} label={closeLabel} />}
            >
              <Icon icon={X} />
            </DrawerClose>
          </div>
          <DrawerTitle inlineActions className={styles.drawerTitle}>
            {menuLabel}
          </DrawerTitle>
          <nav aria-label={navigationLabel} className={styles.drawerNav}>
            <ul role="list" data-site-header-links="drawer">
              {children}
            </ul>
            {(hasMainAction || hasActions) && (
              <div className={styles.drawerActions}>
                {mainAction}
                {actions}
              </div>
            )}
          </nav>
        </div>
      }
      navigationLabel={menuLabel}
    />
  );
}

export type SiteHeaderLinkProps = Omit<PartProps<"a">, "children"> & {
  current?: boolean;
  children: string;
};

export function SiteHeaderLink({
  current,
  children,
  render,
  className,
  ...props
}: SiteHeaderLinkProps) {
  const own = {
    ...nativeFocusOriginProps,
    className: partClassName(styles.link, className),
    "aria-current": current ? "page" : undefined,
    children,
  };

  return <li>{renderElement("a", mergeProps(own, props), render)}</li>;
}
