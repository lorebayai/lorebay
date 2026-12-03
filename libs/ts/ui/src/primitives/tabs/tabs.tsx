"use client";

import { mergeProps } from "@ui-sdk/react/primitive";
import {
  Tabs as UiTabs,
  TabsIndicator as UiTabsIndicator,
  TabsList as UiTabsList,
  TabsPanel as UiTabsPanel,
  TabsTab as UiTabsTab,
  TabsTabIcon as UiTabsTabIcon,
} from "@ui-sdk/react/tabs";
import {
  createContext,
  useCallback,
  useContext,
  useLayoutEffect,
  useRef,
  type ComponentProps,
  type KeyboardEvent,
} from "react";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import styles from "./tabs.module.css";

type TabsVariant = "underline" | "segmented" | "section";

type Selection = {
  value: string | null;
  variant: TabsVariant;
  consumePointerSelection: (value: string | null) => boolean;
};

const SelectionContext = createContext<Selection | null>(null);
const listSelector = '[data-slot="tabs-list"]';
const tabSelector = '[data-slot="tabs-tab"]';
const selectedTabSelector = `${tabSelector}[data-selected]`;

export type TabsProps<Value extends string = string> = Omit<
  ComponentProps<typeof UiTabs<Value>>,
  "className"
> & {
  className?: string;
  variant?: TabsVariant;
};

export function Tabs<Value extends string = string>({
  children,
  className,
  variant = "underline",
  onValueChange,
  ...props
}: TabsProps<Value>) {
  const pointerValue = useRef<string | undefined>(undefined);
  const consumePointerSelection = useCallback((value: string | null) => {
    const pointer = value != null && value === pointerValue.current;
    pointerValue.current = undefined;
    return pointer;
  }, []);

  return (
    <UiTabs
      {...props}
      className={cx(styles.root, className)}
      data-variant={variant}
      onValueChange={(value, details) => {
        const pointer = ["mouse", "touch", "pen"].includes(details.source);
        pointerValue.current = pointer ? (value ?? undefined) : undefined;
        const target = details.event?.target;
        if (target instanceof Element) {
          // Set the transition before ui-sdk measures the new indicator position.
          target
            .closest(listSelector)
            ?.parentElement?.toggleAttribute("data-slide", pointer);
        }
        onValueChange?.(value, details);
        if (details.canceled) pointerValue.current = undefined;
      }}
    >
      {(state) => (
        <SelectionContext.Provider
          value={{ value: state.value, variant, consumePointerSelection }}
        >
          {typeof children === "function" ? children(state) : children}
        </SelectionContext.Provider>
      )}
    </UiTabs>
  );
}

function showScrollEdges(viewport: HTMLDivElement) {
  const max = viewport.scrollWidth - viewport.clientWidth;
  const position = Math.abs(viewport.scrollLeft);
  viewport.toggleAttribute("data-fade-start", position > 1);
  viewport.toggleAttribute("data-fade-end", position < max - 1);
}

function revealTab(viewport: HTMLDivElement, tab: Element, smooth: boolean) {
  const row = viewport.getBoundingClientRect();
  const item = tab.getBoundingClientRect();
  const inset = Math.min(28, Math.max(0, (row.width - item.width) / 2));
  const dx =
    item.left < row.left + inset
      ? item.left - row.left - inset
      : Math.max(0, item.right - row.right + inset);

  viewport.scrollBy({
    left: dx,
    behavior:
      smooth &&
      document.documentElement.dataset.motion !== "reduce" &&
      !window.matchMedia("(prefers-reduced-motion: reduce)").matches
        ? "smooth"
        : "instant",
  });
}

function preserveOuterScroll(event: KeyboardEvent<HTMLDivElement>) {
  const list = event.currentTarget;
  const tab =
    event.target instanceof Element && event.target.closest(tabSelector);
  const keys =
    list.dataset.orientation === "vertical"
      ? ["ArrowUp", "ArrowDown", "Home", "End"]
      : ["ArrowLeft", "ArrowRight", "Home", "End"];
  if (
    event.defaultPrevented ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey ||
    !keys.includes(event.key) ||
    !tab ||
    tab.closest(listSelector) !== list
  ) {
    return;
  }

  const positions: { parent: HTMLElement; top: number; left: number }[] = [];
  for (
    let parent = list.parentElement?.parentElement;
    parent;
    parent = parent.parentElement
  ) {
    positions.push({ parent, top: parent.scrollTop, left: parent.scrollLeft });
  }

  // ui-sdk focuses without preventScroll. Keep its selection and the strip's
  // reveal, and restore ancestor positions before paint.
  queueMicrotask(() => {
    const focused = list.ownerDocument.activeElement;
    if (
      focused === tab ||
      !focused?.matches(tabSelector) ||
      focused.closest(listSelector) !== list
    ) {
      return;
    }

    for (const { parent, top, left } of positions) {
      if (parent.scrollTop !== top || parent.scrollLeft !== left) {
        parent.scrollTo({ top, left, behavior: "instant" });
      }
    }
  });
}

export type TabsListProps = Omit<
  ComponentProps<typeof UiTabsList>,
  "className"
> & { className?: string };

export function TabsList({ className, ...props }: TabsListProps) {
  const viewportRef = useRef<HTMLDivElement>(null);
  const selection = useContext(SelectionContext);
  const value = selection?.value;
  const consumePointerSelection = selection?.consumePointerSelection;

  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    const list = viewport?.querySelector(listSelector);
    if (!viewport || !list) return;

    const resize = new ResizeObserver(() => {
      viewport.removeAttribute("data-slide");
      const tab = list.querySelector(selectedTabSelector);
      if (tab) revealTab(viewport, tab, false);
      showScrollEdges(viewport);
    });
    resize.observe(viewport);
    resize.observe(list);
    return () => {
      resize.disconnect();
    };
  }, []);

  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;

    const tab = viewport.querySelector(selectedTabSelector);
    const pointer = consumePointerSelection?.(value ?? null) ?? false;
    viewport.toggleAttribute("data-slide", pointer);
    if (tab) revealTab(viewport, tab, pointer);
    showScrollEdges(viewport);
  }, [value, consumePointerSelection]);

  return (
    <div
      className={styles.viewport}
      data-variant={selection?.variant ?? "underline"}
      ref={viewportRef}
      onScroll={(event) => {
        showScrollEdges(event.currentTarget);
      }}
    >
      <UiTabsList
        {...mergeProps({ onKeyDown: preserveOuterScroll }, props)}
        className={cx(styles.list, className)}
      />
    </div>
  );
}

export type TabsTabProps = Omit<
  ComponentProps<typeof UiTabsTab>,
  "className"
> & { className?: string };

export function TabsTab({ className, value, ...props }: TabsTabProps) {
  return (
    <UiTabsTab
      value={value}
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.tab, className)}
    />
  );
}

export type TabsIndicatorProps = Omit<
  ComponentProps<typeof UiTabsIndicator>,
  "className"
> & { className?: string };

export function TabsIndicator({ className, ...props }: TabsIndicatorProps) {
  return (
    <UiTabsIndicator {...props} className={cx(styles.indicator, className)} />
  );
}

export type TabsPanelProps = Omit<
  ComponentProps<typeof UiTabsPanel>,
  "className"
> & { className?: string };

export function TabsPanel({ className, ...props }: TabsPanelProps) {
  return <UiTabsPanel {...props} className={cx(styles.panel, className)} />;
}

export type TabsTabIconProps = Omit<
  ComponentProps<typeof UiTabsTabIcon>,
  "className"
> & { className?: string };

export function TabsTabIcon({ className, ...props }: TabsTabIconProps) {
  return <UiTabsTabIcon {...props} className={cx(styles.icon, className)} />;
}
