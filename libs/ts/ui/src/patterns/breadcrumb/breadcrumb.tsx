"use client";

import { ChevronLeft, ChevronRight, Ellipsis, Folder } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import { IconButton } from "../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../primitives/menu";
import { cx } from "../../styles/cx";
import styles from "./breadcrumb.module.css";

export interface BreadcrumbAncestor {
  label: string;
  href: string;
}

export interface BreadcrumbProps {
  /** Linked ancestors with distinct hrefs, ordered from the root to the parent. */
  ancestors: readonly BreadcrumbAncestor[];
  /** A plain-text label shown before the path. */
  prefix?: string;
  current: string;
  label?: string;
  overflowLabel?: string;
  className?: string;
  appearance?: "settings";
}

const separator = <Icon icon={ChevronRight} className={styles.separator} />;

export function Breadcrumb({
  ancestors,
  prefix,
  current,
  label,
  overflowLabel,
  className,
  appearance,
}: BreadcrumbProps) {
  const t = useTranslations();
  const resolvedLabel = label ?? t("ui.patterns.breadcrumb.label");
  const resolvedOverflowLabel =
    overflowLabel ?? t("ui.patterns.breadcrumb.overflow");
  const navRef = useRef<HTMLElement>(null);
  const fullPathRef = useRef<HTMLDivElement>(null);
  const [overflows, setOverflows] = useState(false);
  const parent = ancestors.at(-1);
  const middle = ancestors.slice(1, -1);
  const hasMiddle = middle.length > 0;

  useLayoutEffect(() => {
    const nav = navRef.current;
    const fullPath = fullPathRef.current;
    if (!nav || !fullPath) return;
    const measure = () => {
      setOverflows(fullPath.offsetWidth > nav.clientWidth);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(nav);
    observer.observe(fullPath);
    return () => {
      observer.disconnect();
    };
  }, [hasMiddle]);

  return (
    <nav
      ref={navRef}
      aria-label={resolvedLabel}
      className={cx(styles.breadcrumb, className)}
      data-appearance={appearance}
      data-overflow={overflows || undefined}
      data-has-parent={Boolean(parent) || undefined}
    >
      {hasMiddle && (
        <div className={styles.measure} aria-hidden="true">
          <div ref={fullPathRef} className={styles.list}>
            {prefix && (
              <span className={styles.crumb}>
                {prefix}
                {separator}
              </span>
            )}
            {ancestors.map(({ href, label: name }) => (
              <span key={href} className={styles.crumb}>
                {name}
                {separator}
              </span>
            ))}
            <span>{current}</span>
          </div>
        </div>
      )}
      <ol className={styles.list} role="list">
        {prefix && (
          <li className={styles.crumb}>
            <span className={styles.prefix}>{prefix}</span>
            {separator}
          </li>
        )}
        {ancestors.slice(0, 1).map(({ href, label: name }) => (
          <li key={href} className={styles.crumb}>
            <a className={styles.link} href={href}>
              <span>{name}</span>
            </a>
            {separator}
          </li>
        ))}
        {hasMiddle && (
          <li className={cx(styles.crumb, styles.more)}>
            <Menu presentation="popover">
              <MenuTrigger
                render={
                  <IconButton
                    className={styles.trigger}
                    icon={Ellipsis}
                    label={resolvedOverflowLabel}
                    size="sm"
                  />
                }
              />
              <MenuContent sideOffset={6}>
                {middle.map(({ href, label: name }) => (
                  <MenuItem
                    key={href}
                    value={href}
                    className={styles.menuItem}
                    render={<a href={href} />}
                  >
                    <Icon icon={Folder} />
                    {name}
                  </MenuItem>
                ))}
              </MenuContent>
            </Menu>
            {separator}
          </li>
        )}
        {ancestors.slice(1).map(({ href, label: name }, index) => (
          <li
            key={href}
            className={cx(styles.crumb, index < middle.length && styles.middle)}
          >
            <a className={styles.link} href={href}>
              <span>{name}</span>
            </a>
            {separator}
          </li>
        ))}
        <li className={styles.crumb}>
          <span className={styles.current} aria-current="page">
            {current}
          </span>
        </li>
      </ol>
      {parent && (
        <a className={styles.back} href={parent.href}>
          <Icon icon={ChevronLeft} className={styles.backIcon} />
          <span>{parent.label}</span>
        </a>
      )}
    </nav>
  );
}
