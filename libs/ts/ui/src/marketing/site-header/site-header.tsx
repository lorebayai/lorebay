"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { cloneElement, type ReactElement, type ReactNode } from "react";
import { TopBar } from "../../blocks/shell/top-bar";
import { Logo } from "../../brand/logo";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import styles from "./site-header.module.css";

export type SiteHeaderProps = Omit<PartProps<"header">, "children"> & {
  home: ReactElement;
  navigationLabel: string;
  menuLabel: string;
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
  children,
  actions,
  mainAction,
  ...props
}: SiteHeaderProps) {
  const hasActions = actions != null && typeof actions !== "boolean";
  const hasMainAction = mainAction != null && typeof mainAction !== "boolean";

  return (
    <TopBar
      {...props}
      start={
        <span className={styles.home}>
          {cloneElement(home, undefined, <Logo />)}
        </span>
      }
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
        <nav aria-label={navigationLabel} className={styles.drawer}>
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
