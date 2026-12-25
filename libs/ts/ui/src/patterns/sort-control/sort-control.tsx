"use client";

import { ChevronsUpDown } from "lucide-react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import {
  Menu,
  MenuContent,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
  type MenuProps,
} from "../../primitives/menu";
import { cx } from "../../styles/cx";
import styles from "./sort-control.module.css";

export type SortOption = {
  value: string;
  label: string;
  disabled?: boolean;
};

export type SortControlProps = {
  options: readonly SortOption[];
  value: string;
  onValueChange: (value: string) => void;
  size?: "sm" | "phone";
  disabled?: boolean;
  className?: string;
  defaultOpen?: boolean;
  presentation?: MenuProps["presentation"];
  /** The menu's name, and the trigger's when no option is selected. */
  label?: string;
  /** The trigger's accessible name, given the selected option's label. */
  triggerLabel?: (option: string) => string;
};

export function SortControl(props: SortControlProps) {
  const t = useTranslations();
  const { label: sortLabel, triggerLabel } = props;
  const resolvedSortLabel = sortLabel ?? t("ui.patterns.sortControl.label");
  const resolvedTriggerLabel =
    triggerLabel ??
    ((option: string) => t("ui.patterns.sortControl.triggerLabel", { option }));
  const selected = props.options.find((option) => option.value === props.value);
  const label = selected?.label ?? resolvedSortLabel;

  return (
    <Menu presentation={props.presentation} defaultOpen={props.defaultOpen}>
      <MenuTrigger
        disabled={props.disabled || !selected}
        aria-label={selected ? resolvedTriggerLabel(label) : resolvedSortLabel}
        render={
          <Button
            size="sm"
            className={cx(
              styles.trigger,
              props.size === "phone" && styles.phone,
              props.className,
            )}
          />
        }
      >
        <span className={styles.content} data-size={props.size ?? "sm"}>
          <Icon icon={ChevronsUpDown} className={styles.icon} />
          <span className={styles.label}>{label}</span>
        </span>
      </MenuTrigger>
      <MenuContent variant="view" align="end" aria-label={resolvedSortLabel}>
        <MenuRadioGroup value={props.value} onValueChange={props.onValueChange}>
          {props.options.map((option) => (
            <MenuRadioItem
              key={option.value}
              value={option.value}
              disabled={option.disabled}
              closeOnSelect
            >
              {option.label}
              <MenuItemIndicator />
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}
