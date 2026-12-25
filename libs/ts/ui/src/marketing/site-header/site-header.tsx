"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { X } from "lucide-react";
import {
  cloneElement,
  useCallback,
  useEffect,
  useRef,
  type FocusEvent,
  type KeyboardEvent,
  type PointerEvent,
  type ReactElement,
  type ReactNode,
} from "react";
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
  closeLabel,
  children,
  actions,
  mainAction,
  className,
  onNavigationOpenChange,
  onKeyDownCapture,
  onPointerDownCapture,
  ...props
}: SiteHeaderProps) {
  const t = useTranslations();
  const resolvedCloseLabel =
    closeLabel ?? t("ui.marketing.siteHeader.closeMenu");
  const hasActions = actions != null && typeof actions !== "boolean";
  const hasMainAction = mainAction != null && typeof mainAction !== "boolean";
  const openingOrigin = useRef<"keyboard" | "pointer">("pointer");
  const initialFocusPending = useRef(true);
  const controlledOpen = props.navigationOpen;

  useEffect(() => {
    if (controlledOpen === false) {
      openingOrigin.current = "pointer";
      initialFocusPending.current = true;
    }
  }, [controlledOpen]);

  const bindCloseButton = useCallback((element: HTMLButtonElement | null) => {
    // TopBar passes initialFocus="auto"; autofocus directs non-touch initial focus to the close button.
    element?.setAttribute("autofocus", "");
  }, []);

  const handleCloseFocus = useCallback(
    (event: FocusEvent<HTMLButtonElement>) => {
      if (!initialFocusPending.current) {
        return;
      }
      initialFocusPending.current = false;
      const origin = openingOrigin.current;
      openingOrigin.current = "pointer";
      // Suppress the initial focus ring unless the drawer was opened from the keyboard.
      event.currentTarget.dataset.focusOrigin = origin;
    },
    [],
  );

  const handleKeyDownCapture = useCallback(
    (event: KeyboardEvent<HTMLElement>) => {
      if (
        event.target instanceof Element &&
        event.target.closest('[data-slot="drawer-trigger"]') &&
        (event.key === "Enter" || event.key === " ")
      ) {
        openingOrigin.current = "keyboard";
        initialFocusPending.current = true;
      } else {
        initialFocusPending.current = false;
      }
      onKeyDownCapture?.(event);
    },
    [onKeyDownCapture],
  );

  const handlePointerDownCapture = useCallback(
    (event: PointerEvent<HTMLElement>) => {
      if (
        event.target instanceof Element &&
        event.target.closest('[data-slot="drawer-trigger"]')
      ) {
        openingOrigin.current = "pointer";
        initialFocusPending.current = true;
      }
      onPointerDownCapture?.(event);
    },
    [onPointerDownCapture],
  );

  const handleDrawerKeyDownCapture = useCallback(() => {
    initialFocusPending.current = false;
  }, []);

  const homeLink = (
    <span className={styles.home}>
      {cloneElement(home, undefined, <Logo />)}
    </span>
  );

  return (
    <TopBar
      {...props}
      onKeyDownCapture={handleKeyDownCapture}
      onPointerDownCapture={handlePointerDownCapture}
      onNavigationOpenChange={(nextOpen) => {
        if (!nextOpen) {
          openingOrigin.current = "pointer";
          initialFocusPending.current = true;
        }
        onNavigationOpenChange?.(nextOpen);
      }}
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
        <div
          className={styles.drawer}
          onKeyDownCapture={handleDrawerKeyDownCapture}
        >
          <div className={styles.drawerHeader}>
            {homeLink}
            <DrawerClose
              className={styles.drawerClose}
              render={
                <IconButton
                  ref={bindCloseButton}
                  icon={X}
                  label={resolvedCloseLabel}
                  size="touch"
                  onFocus={handleCloseFocus}
                />
              }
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
