"use client";

import { useTranslations } from "#translator";
import { SlidersHorizontal, type LucideIcon } from "lucide-react";
import { useState } from "react";
import { Button } from "../../primitives/button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "../../primitives/popover";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "../../primitives/select";
import { Switch, SwitchThumb } from "../../primitives/switch";
import { cx } from "../../styles/cx";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../phone-sheet";
import styles from "./display-menu.module.css";

export type DisplayFilterOption = {
  value: string;
  label: string;
};

export type DisplayMenuFilter = {
  id: string;
  label: string;
  value?: string;
  options: readonly DisplayFilterOption[];
  onChange: (value: string | undefined) => void;
};

export type DisplayMenuSort = {
  value: string;
  options: readonly DisplayFilterOption[];
  onChange: (value: string) => void;
};

export type DisplayMenuShow = {
  id: string;
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
};

export type DisplayMenuProps = {
  sort?: DisplayMenuSort;
  filters?: readonly DisplayMenuFilter[];
  shows?: readonly DisplayMenuShow[];
  unreadOnly?: {
    checked: boolean;
    onChange: (checked: boolean) => void;
  };
  onMarkAllRead?: () => void;
  changed?: boolean;
  onReset?: () => void;
  presentation?: "popover" | "sheet";
  className?: string;
  triggerLabel?: string;
  triggerIcon?: LucideIcon;
  /** Shows an icon-only button on compact headers. */
  iconOnly?: boolean;
};

const allValue = "__all__";

export function DisplayMenu({
  sort,
  filters = [],
  shows = [],
  unreadOnly,
  onMarkAllRead,
  changed = false,
  onReset,
  presentation = "popover",
  className,
  triggerLabel,
  triggerIcon = SlidersHorizontal,
  iconOnly = false,
}: DisplayMenuProps) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  const label = triggerLabel ?? t("ui.patterns.displayMenu.trigger");
  const ariaLabel = changed
    ? t("ui.patterns.displayMenu.triggerChanged")
    : label;

  const trigger = (
    <Button
      type="button"
      variant={iconOnly ? "ghost" : "secondary"}
      size="sm"
      leadingIcon={triggerIcon}
      className={cx(styles.trigger, className)}
      aria-label={ariaLabel}
      data-changed={changed || undefined}
      data-icon-only={iconOnly || undefined}
    >
      {!iconOnly && label}
      {changed && <span className={styles.dot} aria-hidden="true" />}
    </Button>
  );

  const controls = (
    <div className={styles.body}>
      {filters.length > 0 && (
        <div className={styles.group}>
          {filters.map((filter) => (
            <div key={filter.id} className={styles.row}>
              <span className={styles.rowLabel}>{filter.label}</span>
              <Select
                value={filter.value ?? allValue}
                onValueChange={(next) => {
                  filter.onChange(
                    !next || next === allValue ? undefined : next,
                  );
                }}
              >
                <SelectTrigger
                  className={styles.selectTrigger}
                  aria-label={filter.label}
                >
                  <SelectValue>
                    {filter.value
                      ? (filter.options.find((o) => o.value === filter.value)
                          ?.label ?? filter.value)
                      : t("ui.patterns.displayMenu.all")}
                  </SelectValue>
                </SelectTrigger>
                <SelectContent>
                  <SelectList>
                    <SelectItem value={allValue}>
                      {t("ui.patterns.displayMenu.all")}
                    </SelectItem>
                    {filter.options.map((option) => (
                      <SelectItem key={option.value} value={option.value}>
                        {option.label}
                      </SelectItem>
                    ))}
                  </SelectList>
                </SelectContent>
              </Select>
            </div>
          ))}
        </div>
      )}
      {sort && sort.options.length > 1 && (
        <div className={styles.group}>
          <div className={styles.row}>
            <span className={styles.rowLabel}>
              {t("ui.patterns.displayMenu.sort")}
            </span>
            <Select
              value={sort.value}
              onValueChange={(next) => {
                if (next) sort.onChange(next);
              }}
            >
              <SelectTrigger
                className={styles.selectTrigger}
                aria-label={t("ui.patterns.displayMenu.sort")}
              >
                <SelectValue>
                  {sort.options.find((o) => o.value === sort.value)?.label ??
                    sort.value}
                </SelectValue>
              </SelectTrigger>
              <SelectContent>
                <SelectList>
                  {sort.options.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                      {option.label}
                    </SelectItem>
                  ))}
                </SelectList>
              </SelectContent>
            </Select>
          </div>
        </div>
      )}
      {(shows.length > 0 || unreadOnly) && (
        <div className={styles.group}>
          <span className={styles.groupTitle}>
            {t("ui.patterns.displayMenu.show")}
          </span>
          {shows.map((item) => (
            <label key={item.id} className={styles.switchRow}>
              <span className={styles.rowLabel}>{item.label}</span>
              <Switch
                checked={item.checked}
                onCheckedChange={(checked) => {
                  item.onChange(checked);
                }}
              >
                <SwitchThumb />
              </Switch>
            </label>
          ))}
          {unreadOnly && (
            <label className={styles.switchRow}>
              <span className={styles.rowLabel}>
                {t("ui.patterns.displayMenu.unreadOnly")}
              </span>
              <Switch
                checked={unreadOnly.checked}
                onCheckedChange={(checked) => {
                  unreadOnly.onChange(checked);
                }}
              >
                <SwitchThumb />
              </Switch>
            </label>
          )}
        </div>
      )}
      {(onMarkAllRead || (changed && onReset)) && (
        <div className={styles.footer}>
          {onMarkAllRead && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => {
                onMarkAllRead();
                setOpen(false);
              }}
            >
              {t("ui.patterns.displayMenu.markAllRead")}
            </Button>
          )}
          {changed && onReset && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className={styles.reset}
              onClick={() => {
                onReset();
              }}
            >
              {t("ui.patterns.displayMenu.reset")}
            </Button>
          )}
        </div>
      )}
    </div>
  );

  if (presentation === "sheet") {
    return (
      <PhoneSheet open={open} onOpenChange={setOpen}>
        <PhoneSheetTrigger render={trigger} />
        <PhoneSheetContent title={label}>
          {controls}
          <div className={styles.sheetDone}>
            <Button
              type="button"
              variant="primary"
              size="touch"
              onClick={() => {
                setOpen(false);
              }}
            >
              {t("ui.patterns.displayMenu.done")}
            </Button>
          </div>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  return (
    <Popover open={open} onOpenChange={setOpen} presentation="popover">
      <PopoverTrigger render={trigger} />
      <PopoverContent align="end" aria-label={label} className={styles.popover}>
        {controls}
      </PopoverContent>
    </Popover>
  );
}
