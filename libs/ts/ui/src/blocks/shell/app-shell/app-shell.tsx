"use client";

import { useTranslations } from "#translator";
import { ChevronLeft, ChevronRight, type LucideIcon } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type FocusEvent,
  type MouseEventHandler,
  type ReactNode,
  type UIEvent,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { revealItem, showScrollEdges } from "../../../styles/scroll-edges";
import { TopBar } from "../top-bar";
import styles from "./app-shell.module.css";

export interface AppShellItem {
  id: string;
  label: string;
  description?: string;
  icon: LucideIcon;
  href?: string;
  onClick?: MouseEventHandler<HTMLAnchorElement | HTMLButtonElement>;
  current?: boolean;
  count?: number;
  changed?: boolean;
  phoneChanged?: boolean;
}

export interface AppShellLayout {
  compact: boolean;
}

export interface AppShellSection {
  id: string;
  label: string;
  href?: string;
  onClick?: MouseEventHandler<HTMLAnchorElement | HTMLButtonElement>;
  current?: boolean;
}

type ResponsiveSlot = (layout: AppShellLayout) => ReactNode;

export interface AppShellProps {
  areas: readonly AppShellItem[];
  phoneTabs: readonly AppShellItem[];
  /** Names the desktop rail. */
  areasLabel?: string;
  /** Names the phone dock. */
  phoneTabsLabel?: string;
  sidebar?: ReactNode;
  namespaceMenu?: ReactNode;
  account?: ReactNode;
  breadcrumb: ReactNode;
  phoneIdentity: ResponsiveSlot;
  phoneSections?: ReactNode;
  search: ResponsiveSlot;
  back?: ReactNode;
  children: ReactNode | ResponsiveSlot;
  /** Set `--app-shell-height` or `--app-shell-phone-height` here to size an embedded shell; it fills `100dvh` otherwise. */
  className?: string;
  scrollPhoneWorkspace?: boolean;
  scrollDesktopNavigation?: boolean;
  hideDesktopHeader?: boolean;
  phoneWorkspaceFooter?: ReactNode;
  /** Hides the shell's phone header and space sections where the page draws, or is loading, its own header. */
  phonePage?: "full";
}

function NavigationItem({
  item,
  phone,
}: {
  item: AppShellItem;
  phone?: boolean;
}) {
  const formats = useFormats();
  const {
    label,
    description,
    icon,
    href,
    onClick,
    current,
    count,
    changed,
    phoneChanged,
  } = item;
  const props = {
    className: phone ? styles.tab : styles.area,
    "data-area": item.id,
    "aria-description": description,
    "aria-current": current ? ("page" as const) : undefined,
    onClick,
  };
  const contents = (
    <>
      <span className={styles.itemIcon}>
        <Icon icon={icon} size="md" />
        {(phone ? phoneChanged : changed) && (
          <span className={styles.dot} aria-hidden="true" />
        )}
        {phone ? (
          <span className={styles.phoneBadge}>
            <Badge count={count} size="sm" placement="phone" />
          </span>
        ) : (
          <Badge count={count} size="sm" placement="rail" />
        )}
      </span>
      <span>
        {label}
        {count != null && Number.isInteger(count) && count > 0 && (
          <VisuallyHidden> {formats.number(count)}</VisuallyHidden>
        )}
      </span>
    </>
  );
  return href ? (
    <a {...props} href={href}>
      {contents}
    </a>
  ) : (
    <button {...props} type="button">
      {contents}
    </button>
  );
}

function useScrollRow<T extends HTMLElement>(
  current: string | undefined,
  edgeInset = 28,
) {
  const scrollport = useRef<T>(null);
  const [edges, setEdges] = useState({ start: false, end: false });

  useLayoutEffect(() => {
    const viewport = scrollport.current;
    const list = viewport?.firstElementChild;
    if (!viewport || !list) return;

    function sync(target: HTMLElement) {
      showScrollEdges(target);
      const start = target.hasAttribute("data-fade-start");
      const end = target.hasAttribute("data-fade-end");
      setEdges((previous) =>
        previous.start === start && previous.end === end
          ? previous
          : { start, end },
      );
    }

    function layout() {
      if (!viewport || !list) return;
      const active = list.querySelector('[aria-current="page"]');
      if (active) revealItem(viewport, active, false, edgeInset);
      sync(viewport);
    }

    layout();
    const observer = new ResizeObserver(layout);
    observer.observe(viewport);
    observer.observe(list);
    return () => {
      observer.disconnect();
    };
  }, [current, edgeInset]);

  function scrollByEdge(direction: "start" | "end") {
    const viewport = scrollport.current;
    if (!viewport) return;
    const sign = getComputedStyle(viewport).direction === "rtl" ? -1 : 1;
    const amount = Math.max(96, Math.round(viewport.clientWidth * 0.6));
    viewport.scrollBy({
      left: (direction === "end" ? 1 : -1) * sign * amount,
      behavior:
        document.documentElement.dataset.motion !== "reduce" &&
        !window.matchMedia("(prefers-reduced-motion: reduce)").matches
          ? "smooth"
          : "instant",
    });
  }

  return {
    edges,
    scrollByEdge,
    props: {
      ref: scrollport,
      onScroll: (event: UIEvent<T>) => {
        const target = event.currentTarget;
        showScrollEdges(target);
        const start = target.hasAttribute("data-fade-start");
        const end = target.hasAttribute("data-fade-end");
        setEdges((previous) =>
          previous.start === start && previous.end === end
            ? previous
            : { start, end },
        );
      },
      // A press that scrolled the row would move its target from under the pointer.
      onFocus: (event: FocusEvent<T>) => {
        if (event.target.matches(":focus-visible"))
          revealItem(event.currentTarget, event.target, false, edgeInset);
      },
    },
  };
}

/** The section links a scope shows below the phone header, for `phoneSections`. */
export function AppShellSections({
  label,
  sections,
}: {
  label: string;
  sections: readonly AppShellSection[];
}) {
  // Matches `--space-2xl` edge buttons so active and focused labels clear them.
  const row = useScrollRow<HTMLElement>(
    sections.find(({ current }) => current)?.id,
    48,
  );

  return (
    <div className={styles.sectionsWrap}>
      {row.edges.start && (
        <button
          type="button"
          tabIndex={-1}
          aria-hidden="true"
          className={styles.sectionsEdge}
          data-edge="start"
          onClick={() => {
            row.scrollByEdge("start");
          }}
        >
          <Icon icon={ChevronLeft} size="sm" />
        </button>
      )}
      <nav {...row.props} aria-label={label} className={styles.sections}>
        <div className={styles.sectionList}>
          {sections.map(({ id, label: name, href, onClick, current }) => {
            const props = {
              className: styles.section,
              "aria-current": current ? ("page" as const) : undefined,
              onClick,
            };
            return href ? (
              <a key={id} {...props} href={href}>
                {name}
              </a>
            ) : (
              <button key={id} {...props} type="button">
                {name}
              </button>
            );
          })}
        </div>
      </nav>
      {row.edges.end && (
        <button
          type="button"
          tabIndex={-1}
          aria-hidden="true"
          className={styles.sectionsEdge}
          data-edge="end"
          onClick={() => {
            row.scrollByEdge("end");
          }}
        >
          <Icon icon={ChevronRight} size="sm" />
        </button>
      )}
    </div>
  );
}

/** Runs its children to the workspace edges in the phone layout. */
export function AppShellBleed({ className, ...props }: ComponentProps<"div">) {
  return <div className={cx(styles.bleed, className)} {...props} />;
}

export function AppShell({
  areas,
  phoneTabs,
  areasLabel,
  phoneTabsLabel,
  sidebar,
  namespaceMenu,
  account,
  breadcrumb,
  phoneIdentity,
  phoneSections,
  search,
  back,
  children,
  className,
  scrollPhoneWorkspace,
  scrollDesktopNavigation,
  hideDesktopHeader,
  phoneWorkspaceFooter,
  phonePage,
}: AppShellProps) {
  const t = useTranslations();
  const frame = useRef<HTMLDivElement>(null);
  const [compact, setCompact] = useState(false);
  const tabRow = useScrollRow<HTMLDivElement>(
    phoneTabs.find(({ current }) => current)?.id,
  );

  useLayoutEffect(() => {
    const element = frame.current;
    if (!element) return;
    const measure = () => {
      setCompact(
        getComputedStyle(element)
          .getPropertyValue("--app-shell-compact")
          .trim() === "1",
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (element.parentElement) observer.observe(element.parentElement);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);

  return (
    <div className={cx(styles.container, className)}>
      <div
        ref={frame}
        className={styles.frame}
        data-phone-page={phonePage}
        data-sidebar={sidebar != null || undefined}
        data-scroll-phone-workspace={scrollPhoneWorkspace || undefined}
        data-scroll-desktop-navigation={scrollDesktopNavigation || undefined}
      >
        <nav
          className={styles.rail}
          data-shell-nav="areas"
          aria-label={areasLabel ?? t("ui.blocks.appShell.areas")}
        >
          {!compact && namespaceMenu != null && (
            <div className={styles.namespaceMenu}>{namespaceMenu}</div>
          )}
          {areas.map((item) => (
            <NavigationItem key={item.id} item={item} />
          ))}
          {!compact && account != null && (
            <div className={styles.account}>{account}</div>
          )}
        </nav>
        {!compact && sidebar != null && (
          <div className={styles.sidebar}>{sidebar}</div>
        )}
        <div
          className={styles.workspace}
          data-footer={phoneWorkspaceFooter != null || undefined}
        >
          <TopBar
            className={hideDesktopHeader ? styles.phoneHeader : undefined}
            variant="shell"
            start={
              <div className={styles.topStart}>
                {back}
                <div className={styles.breadcrumb}>{breadcrumb}</div>
                <InlineOverflow as="div" className={styles.phoneIdentity}>
                  {phoneIdentity({ compact })}
                </InlineOverflow>
              </div>
            }
            end={<div className={styles.search}>{search({ compact })}</div>}
          />
          {phoneSections != null && (
            <div className={styles.phoneSections}>{phoneSections}</div>
          )}
          <main className={styles.content}>
            {typeof children === "function" ? children({ compact }) : children}
          </main>
          {compact && phoneWorkspaceFooter != null && (
            <aside className={styles.workspaceFooter}>
              {phoneWorkspaceFooter}
            </aside>
          )}
        </div>
        <nav
          className={styles.dock}
          data-shell-nav="sections"
          aria-label={phoneTabsLabel ?? t("ui.blocks.appShell.sections")}
        >
          <div {...tabRow.props} className={styles.tabs}>
            <div className={styles.tabList}>
              {phoneTabs.map((item) => (
                <NavigationItem key={item.id} item={item} phone />
              ))}
            </div>
          </div>
        </nav>
      </div>
    </div>
  );
}
