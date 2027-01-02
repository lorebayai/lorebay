"use client";

import { useTranslations } from "#translator";
import {
  ChevronDown,
  ChevronRight,
  Ellipsis,
  type LucideIcon,
} from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type MouseEventHandler,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { InlineOverflow } from "../../../styles/inline-overflow";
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
}

export interface AppShellLayout {
  compact: boolean;
}

export interface AppShellSection {
  id: string;
  label: string;
  icon?: LucideIcon;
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
  /** Marks the covered workspace inert while phone Search is open above the dock. Place the palette in `overlay` or outside the shell. */
  phoneSearchOpen?: boolean;
  /** Content rendered beside the workspace so it stays interactive while phone Search makes the workspace inert. */
  overlay?: ResponsiveSlot;
}

function NavigationItem({
  item,
  phone,
}: {
  item: AppShellItem;
  phone?: boolean;
}) {
  const formats = useFormats();
  const { label, description, icon, href, onClick, current, count, changed } =
    item;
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
        {changed && <span className={styles.dot} aria-hidden="true" />}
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

/** The section links a scope shows below the phone header, for `phoneSections`. */
export function AppShellSections({
  label,
  sections,
  spaceName,
}: {
  label: string;
  sections: readonly AppShellSection[];
  spaceName?: string;
}) {
  const t = useTranslations();
  const hasOverflow = sections.length > 4;
  const primary = hasOverflow ? sections.slice(0, 3) : sections;
  const overflow = hasOverflow ? sections.slice(3) : [];
  const activeOverflow = overflow.find(({ current }) => current);

  return (
    <nav aria-label={label} className={styles.sections}>
      <div className={styles.sectionList}>
        {primary.map(({ id, label: name, href, onClick, current }) => {
          const props = {
            className: styles.section,
            "aria-current": current ? ("page" as const) : undefined,
            onClick,
          };
          return href ? (
            <a key={id} {...props} href={href}>
              <span className={styles.sectionLabel}>{name}</span>
            </a>
          ) : (
            <button key={id} {...props} type="button">
              <span className={styles.sectionLabel}>{name}</span>
            </button>
          );
        })}
        {overflow.length > 0 && (
          <Menu presentation="sheet">
            <MenuTrigger
              className={styles.section}
              data-more=""
              aria-current={activeOverflow ? "page" : undefined}
            >
              <span className={styles.sectionLabel}>
                {activeOverflow
                  ? activeOverflow.label
                  : t("ui.blocks.appShell.more")}
              </span>
              <Icon
                icon={ChevronDown}
                size="sm"
                className={styles.sectionChevron}
              />
            </MenuTrigger>
            <MenuContent
              aria-label={spaceName ?? label}
              className={styles.moreSheet}
            >
              <MenuGroup>
                {spaceName && (
                  <MenuGroupLabel className={styles.moreHeading}>
                    {spaceName}
                  </MenuGroupLabel>
                )}
                {overflow.map(
                  ({ id, label: name, icon, href, onClick, current }) => (
                    <MenuItem
                      key={id}
                      value={id}
                      className={styles.moreItem}
                      aria-current={current ? "page" : undefined}
                      render={
                        href ? (
                          <a href={href} onClick={onClick} />
                        ) : (
                          <button type="button" onClick={onClick} />
                        )
                      }
                    >
                      {icon && (
                        <span className={styles.moreIconTile}>
                          <Icon icon={icon} size="sm" />
                        </span>
                      )}
                      <span className={styles.moreLabel}>{name}</span>
                      <Icon
                        icon={ChevronRight}
                        size="sm"
                        className={styles.moreChevron}
                      />
                    </MenuItem>
                  ),
                )}
              </MenuGroup>
            </MenuContent>
          </Menu>
        )}
      </div>
    </nav>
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
  phoneSearchOpen,
  overlay,
}: AppShellProps) {
  const t = useTranslations();
  const frame = useRef<HTMLDivElement>(null);
  const dockRef = useRef<HTMLElement>(null);
  const [compact, setCompact] = useState(false);
  const hasDockOverflow = phoneTabs.length > 5;
  const visibleTabs = hasDockOverflow ? phoneTabs.slice(0, 4) : phoneTabs;
  const overflowTabs = hasDockOverflow ? phoneTabs.slice(4) : [];
  const activeOverflowTab = overflowTabs.find(({ current }) => current);
  const overflowChanged = overflowTabs.some(({ changed }) => changed);
  const overflowCount = overflowTabs.reduce(
    (sum, item) =>
      sum +
      (item.count != null && Number.isInteger(item.count) && item.count > 0
        ? item.count
        : 0),
    0,
  );

  useLayoutEffect(() => {
    const element = frame.current;
    if (!element) return;
    const dock = dockRef.current;
    const rootStyle = document.documentElement.style;
    const measure = () => {
      const isCompact =
        getComputedStyle(element)
          .getPropertyValue("--app-shell-compact")
          .trim() === "1";
      setCompact(isCompact);
      if (isCompact && dock) {
        const height =
          getComputedStyle(dock).display === "none"
            ? 0
            : Math.round(dock.getBoundingClientRect().height);
        rootStyle.setProperty("--app-shell-dock-height", `${String(height)}px`);
      } else {
        rootStyle.setProperty("--app-shell-dock-height", "0px");
      }
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (element.parentElement) observer.observe(element.parentElement);
    observer.observe(element);
    if (dock) observer.observe(dock);
    return () => {
      observer.disconnect();
      rootStyle.removeProperty("--app-shell-dock-height");
    };
  }, []);

  return (
    <div className={cx(styles.container, className)}>
      <div
        ref={frame}
        className={styles.frame}
        data-phone-page={phonePage}
        data-phone-tabs={phoneSections != null || undefined}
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
          data-page-frame=""
          inert={compact && phoneSearchOpen ? true : undefined}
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
        {overlay?.({ compact })}
        <nav
          ref={dockRef}
          className={styles.dock}
          data-shell-nav="sections"
          aria-label={phoneTabsLabel ?? t("ui.blocks.appShell.sections")}
        >
          <div className={styles.tabList}>
            {visibleTabs.map((item) => (
              <NavigationItem key={item.id} item={item} phone />
            ))}
            {overflowTabs.length > 0 && (
              <Menu presentation="sheet">
                <MenuTrigger
                  className={styles.tab}
                  data-area="more"
                  aria-current={activeOverflowTab ? "page" : undefined}
                >
                  <span className={styles.itemIcon}>
                    <Icon
                      icon={activeOverflowTab?.icon ?? Ellipsis}
                      size="md"
                    />
                    {overflowChanged && (
                      <span className={styles.dot} aria-hidden="true" />
                    )}
                    {overflowCount > 0 && (
                      <span className={styles.phoneBadge}>
                        <Badge
                          count={overflowCount}
                          size="sm"
                          placement="phone"
                        />
                      </span>
                    )}
                  </span>
                  <span>
                    {activeOverflowTab?.label ?? t("ui.blocks.appShell.more")}
                  </span>
                </MenuTrigger>
                <MenuContent
                  aria-label={t("ui.blocks.appShell.more")}
                  className={styles.moreSheet}
                >
                  {overflowTabs.map((item) => (
                    <MenuItem
                      key={item.id}
                      value={item.id}
                      aria-current={item.current ? "page" : undefined}
                      render={
                        item.href ? (
                          <a href={item.href} onClick={item.onClick} />
                        ) : (
                          <button type="button" onClick={item.onClick} />
                        )
                      }
                    >
                      <Icon icon={item.icon} size="sm" />
                      <span className={styles.moreLabel}>{item.label}</span>
                      {item.changed && <Badge variant="dot" />}
                      <Badge count={item.count} />
                      <Icon
                        icon={ChevronRight}
                        size="sm"
                        className={styles.moreChevron}
                      />
                    </MenuItem>
                  ))}
                </MenuContent>
              </Menu>
            )}
          </div>
        </nav>
      </div>
    </div>
  );
}
