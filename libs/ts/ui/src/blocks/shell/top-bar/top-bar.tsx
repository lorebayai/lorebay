"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Menu } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerTrigger,
} from "../../../primitives/drawer";
import { IconButton } from "../../../primitives/icon-button";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./top-bar.module.css";

export type TopBarProps = Omit<PartProps<"header">, "children"> & {
  variant?: "page" | "shell";
  start?: ReactNode;
  end?: ReactNode;
  navigationOpen?: boolean;
  defaultNavigationOpen?: boolean;
  onNavigationOpenChange?: (open: boolean) => void;
} & (
    | { navigation?: undefined; navigationLabel?: undefined }
    | { navigation: ReactNode; navigationLabel: string }
  );

export function TopBar({
  variant = "page",
  start,
  end,
  navigation,
  navigationLabel,
  navigationOpen,
  defaultNavigationOpen = false,
  onNavigationOpenChange,
  render,
  className,
  ...props
}: TopBarProps) {
  const [localOpen, setLocalOpen] = useState(defaultNavigationOpen);
  const navigationBody = useRef<HTMLDivElement>(null);
  const drawerTouch = useRef<{
    content: HTMLDivElement;
    start: Touch | null;
  } | null>(null);
  const open = navigationOpen ?? localOpen;
  const hasNavigation = navigationLabel !== undefined;

  function clearDrawerTouch() {
    drawerTouch.current?.content.removeAttribute("data-stationary-touch");
    drawerTouch.current = null;
  }

  function setOpen(nextOpen: boolean) {
    if (navigationOpen === undefined) {
      setLocalOpen(nextOpen);
    }
    onNavigationOpenChange?.(nextOpen);
  }

  const closeOnWideViewport = useEffectEvent(() => {
    setOpen(false);
  });

  useEffect(() => {
    if (!hasNavigation || !open) {
      return;
    }
    const breakpoint = getComputedStyle(document.documentElement)
      .getPropertyValue("--space-breakpoint-sm")
      .trim();
    const viewport = matchMedia(`(min-width: ${breakpoint})`);
    const closeIfWide = () => {
      if (viewport.matches) {
        closeOnWideViewport();
      }
    };

    closeIfWide();
    viewport.addEventListener("change", closeIfWide);
    return () => {
      viewport.removeEventListener("change", closeIfWide);
    };
  }, [hasNavigation, open]);

  const own = {
    className: partClassName(styles.topBar, className),
    "data-variant": variant,
    children: (
      <>
        <div className={styles.start}>
          {hasNavigation && (
            <Drawer
              side="start"
              themeColor
              open={open}
              onOpenChange={(nextOpen, details) => {
                const { event, reason } = details;
                const touchStart = drawerTouch.current?.start;
                if (
                  !nextOpen &&
                  reason === "swipe" &&
                  event?.type === "touchend" &&
                  event instanceof TouchEvent &&
                  touchStart
                ) {
                  const touchEnd = event.changedTouches.item(0);
                  if (
                    touchEnd?.identifier === touchStart.identifier &&
                    touchEnd.clientX === touchStart.clientX &&
                    touchEnd.clientY === touchStart.clientY
                  ) {
                    // The drawer can report a stationary tap as a swipe during its opening fade.
                    details.cancel();
                    return;
                  }
                }
                setOpen(nextOpen);
              }}
              onOpenChangeComplete={(nextOpen) => {
                if (!nextOpen) {
                  clearDrawerTouch();
                }
              }}
            >
              <DrawerTrigger
                className={styles.navigationTrigger}
                render={<IconButton icon={Menu} label={navigationLabel} />}
              />
              <DrawerBackdrop />
              <DrawerContent
                className={styles.navigation}
                data-navigation-drawer=""
                aria-label={navigationLabel}
                initialFocus="auto"
                onPointerDownCapture={(event) => {
                  clearDrawerTouch();
                  const content = event.currentTarget;
                  if (
                    event.pointerType === "touch" &&
                    event.isPrimary &&
                    content.hasAttribute("data-open") &&
                    (content.hasAttribute("data-sheet-fade") ||
                      Number(getComputedStyle(content).opacity) < 1)
                  ) {
                    drawerTouch.current = { content, start: null };
                    content.setAttribute("data-stationary-touch", "");
                  }
                }}
                onPointerCancelCapture={clearDrawerTouch}
                onTouchStartCapture={(event) => {
                  const touch = drawerTouch.current;
                  if (touch) {
                    const { touches } = event.nativeEvent;
                    touch.start = touches.length === 1 ? touches.item(0) : null;
                    if (!touch.start) {
                      clearDrawerTouch();
                    }
                  }
                }}
                onTouchMoveCapture={clearDrawerTouch}
                onTouchCancelCapture={clearDrawerTouch}
                onContextMenuCapture={clearDrawerTouch}
                onTouchEndCapture={() => {
                  const touch = drawerTouch.current;
                  if (touch) {
                    requestAnimationFrame(() => {
                      const animations = touch.content.getAnimations();
                      void Promise.allSettled(
                        animations.map((animation) => animation.finished),
                      ).then(() => {
                        if (drawerTouch.current === touch) {
                          clearDrawerTouch();
                        }
                      });
                    });
                  }
                }}
                onFocus={(event) => {
                  if (event.target === event.currentTarget) {
                    navigationBody.current?.focus({ preventScroll: true });
                  }
                }}
                onClickCapture={(event) => {
                  const link =
                    event.target instanceof Element
                      ? event.target.closest("a[href]")
                      : null;
                  if (link && event.currentTarget.contains(link)) {
                    setOpen(false);
                  }
                }}
              >
                <div
                  ref={navigationBody}
                  className={styles.navigationBody}
                  tabIndex={-1}
                >
                  {navigation}
                </div>
              </DrawerContent>
            </Drawer>
          )}
          {start != null && <div className={styles.startContent}>{start}</div>}
        </div>
        {end != null && <div className={styles.end}>{end}</div>}
      </>
    ),
  };

  return renderElement("header", mergeProps(own, props), render);
}
