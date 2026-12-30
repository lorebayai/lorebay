"use client";

import { useTranslations } from "#translator";
import { InlineOverflow } from "../../../styles/inline-overflow";
import {
  ArrowDownUp,
  ChevronDown,
  ChevronsUpDown,
  LayoutGrid,
  Plus,
  type LucideIcon,
} from "lucide-react";
import { createMenuController } from "@ui-sdk/react/menu";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import {
  Menu,
  MenuContent,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
  type MenuProps,
} from "../../../primitives/menu";
import { Tile, type TileProps } from "../../../primitives/tile";
import styles from "./app-shell.module.css";

export interface AppShellScope {
  id: string;
  label: string;
  icon: LucideIcon;
  tone: TileProps["tone"];
  count?: number;
  changed?: boolean;
  pinned?: boolean;
}

export interface AppShellScopeSwitcherProps {
  scopes: readonly AppShellScope[];
  current: AppShellScope;
  label: string;
  parentLabel?: ReactNode;
  groupLabel: string;
  allLabel: string;
  createLabel: string;
  onSelect: (id: string) => void;
  onAll: () => void;
  onCreate?: () => void;
  createDisabled?: boolean;
  compact?: boolean;
  defaultOpen?: boolean;
  open?: boolean;
  onOpenChange?: MenuProps["onOpenChange"];
  anchor?: HTMLElement;
  focusOnOpen?: "first" | "last" | "popup" | "none";
  finalFocus?: HTMLElement;
  /** Drawn above the space list in the phone sheet only. */
  currentSpaceMenu?: ReactNode;
  /** Drawn after the foot's items in both desktop popover and phone sheet. */
  currentSpaceFoot?: ReactNode;
  /** Adds Arrange spaces to the foot, before All spaces. */
  onArrange?: () => void;
}

export function AppShellScopeSwitcher({
  scopes,
  current,
  label,
  parentLabel,
  groupLabel,
  allLabel,
  createLabel,
  onSelect,
  onAll,
  onCreate,
  createDisabled,
  compact = false,
  defaultOpen,
  open,
  onOpenChange,
  anchor,
  focusOnOpen,
  finalFocus,
  currentSpaceMenu,
  currentSpaceFoot,
  onArrange,
}: AppShellScopeSwitcherProps) {
  const t = useTranslations();
  const title = useId();
  const contentRef = useRef<HTMLDivElement>(null);
  const [controller] = useState(() => createMenuController());
  const [anchoredOpen, setAnchoredOpen] = useState(false);
  const controlledOpen = anchor ? anchoredOpen : open;
  useEffect(() => {
    if (!anchor || !open) return;
    const focus = focusOnOpen ?? "first";
    void controller.open({ anchor, focus });
    if (focus !== "first") return;
    const tick = requestAnimationFrame(() => {
      const checked = contentRef.current?.querySelector<HTMLElement>(
        '[role="menuitemradio"][aria-checked="true"]',
      );
      if (checked && checked.getClientRects().length > 0) {
        checked.focus({ preventScroll: true });
        checked.scrollIntoView({ block: "nearest" });
      }
    });
    return () => {
      cancelAnimationFrame(tick);
    };
  }, [anchor, controller, focusOnOpen, open]);
  const ordered = [
    ...scopes.filter(({ pinned }) => pinned),
    ...scopes.filter(({ pinned }) => !pinned),
  ];

  return (
    <Menu
      controller={anchor ? controller : undefined}
      presentation={compact ? "sheet" : "popover"}
      defaultOpen={defaultOpen}
      open={controlledOpen}
      onOpenChange={(next, details) => {
        if (anchor) setAnchoredOpen(next);
        onOpenChange?.(next, details);
      }}
    >
      {!anchor && (
        <MenuTrigger
          className={styles.scopeTrigger}
          data-size={compact ? "phone" : "desktop"}
          data-scope-switcher=""
          aria-description={label}
        >
          <Tile
            icon={current.icon}
            tone={current.tone}
            size={compact ? "phone" : "sm"}
            className={styles.scopeTile}
          />
          <span className={styles.scopeIdentity}>
            <span className={styles.scopeName}>
              <InlineOverflow
                as="span"
                className={styles.scopeLabel}
                scrollFromControl
              >
                {current.label}
              </InlineOverflow>
              {compact && (
                <Icon icon={ChevronDown} className={styles.scopeChevron} />
              )}
            </span>
            {compact && parentLabel && <small>{parentLabel}</small>}
          </span>
          {!compact &&
            current.count != null &&
            Number.isInteger(current.count) &&
            current.count > 0 && (
              <span className={styles.scopeCount} aria-hidden="true">
                {current.count}
              </span>
            )}
          {!compact && <Icon icon={ChevronsUpDown} size="sm" />}
        </MenuTrigger>
      )}
      <MenuContent
        ref={contentRef}
        aria-labelledby={title}
        className={styles.scopeMenu}
        anchor={anchor}
        finalFocus={finalFocus}
        side={anchor && !compact ? "right" : undefined}
      >
        {compact && currentSpaceMenu}
        {ordered.length > 0 && (
          <>
            <MenuRadioGroup
              aria-labelledby={title}
              value={current.id}
              onValueChange={onSelect}
            >
              <MenuGroupLabel id={title}>{groupLabel}</MenuGroupLabel>
              {ordered.map((scope) => (
                <MenuRadioItem
                  value={scope.id}
                  key={scope.id}
                  className={styles.scopeRow}
                  closeOnSelect
                  label={scope.label}
                >
                  <Tile
                    icon={scope.icon}
                    tone={scope.tone}
                    size="sm"
                    className={styles.scopeRowTile}
                  />
                  <span className={styles.scopeLabel}>{scope.label}</span>
                  {scope.changed && <Badge variant="dot" />}
                  <Badge count={scope.count} />
                  <MenuItemIndicator keepMounted />
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
            <MenuSeparator />
          </>
        )}
        {onArrange && ordered.length > 0 && (
          <MenuItem value="arrange" data-scope-arrange="" onSelect={onArrange}>
            <Icon icon={ArrowDownUp} size="sm" />
            {t("ui.blocks.scopeSwitcher.arrangeSpaces")}
          </MenuItem>
        )}
        <MenuItem value="all" onSelect={onAll}>
          <Icon icon={LayoutGrid} size="sm" />
          {allLabel}
        </MenuItem>
        {onCreate && (
          <MenuItem
            value="create"
            onSelect={onCreate}
            disabled={createDisabled}
          >
            <Icon icon={Plus} size="sm" />
            {createLabel}
          </MenuItem>
        )}
        {currentSpaceFoot && (
          <>
            {!compact && <MenuSeparator />}
            {currentSpaceFoot}
          </>
        )}
      </MenuContent>
    </Menu>
  );
}
