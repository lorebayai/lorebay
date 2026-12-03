"use client";

import { ChevronDown, X } from "lucide-react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuItemIndicator,
  MenuTrigger,
} from "../../primitives/menu";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import type { WidgetGridLabels } from "./labels";
import { widgetSizes, type WidgetGridItem } from "./layout";
import styles from "./widget-grid.module.css";

const columnSizes = { S: "S, small", M: "M, medium", L: "L, large" };

export function WidgetGridControls({
  item,
  variant,
  title,
  labels,
  allowedSizes,
  spaces,
  disabled,
  onResize,
  onScope,
  onRemove,
}: {
  item: WidgetGridItem;
  variant?: "columns";
  title: string;
  labels: WidgetGridLabels;
  allowedSizes: readonly WidgetGridItem["size"][];
  spaces: readonly { id: string; label: string }[];
  disabled: boolean;
  onResize: (size: WidgetGridItem["size"]) => void;
  onScope: (scope: readonly string[]) => void;
  onRemove: (pointer: boolean) => void;
}) {
  const scope = item.scope ?? [];
  const first = spaces.find(({ id }) => id === scope[0])?.label ?? scope[0];
  const scopeLabel = !first
    ? labels.allSpaces
    : scope.length > 1
      ? `${first}, +${String(scope.length - 1)}`
      : first;
  return (
    <div className={styles.widgetControls} data-variant={variant}>
      <SegmentedControl
        className={styles.sizes}
        aria-label={labels.sizeOf(title)}
        value={item.size}
        onValueChange={(value) => {
          const size = widgetSizes.find((size) => size === value);
          if (size) onResize(size);
        }}
        disabled={disabled}
      >
        {widgetSizes.map((size) => (
          <SegmentedControlItem
            key={size}
            className={styles.size}
            value={size}
            disabled={!allowedSizes.includes(size)}
            aria-label={
              variant === "columns" ? columnSizes[size] : labels.sizes[size]
            }
          >
            {size}
          </SegmentedControlItem>
        ))}
      </SegmentedControl>
      {spaces.length > 0 && (
        <Menu presentation={variant === "columns" ? "popover" : undefined}>
          <MenuTrigger
            render={
              <Button
                variant="ghost"
                size="sm"
                className={styles.scope}
                aria-label={`${labels.spacesFor(title)}: ${variant === "columns" && scope.length ? `Spaces, ${scopeLabel}` : scopeLabel}`}
                disabled={disabled}
              >
                <span>
                  {variant === "columns" && scope.length
                    ? "Spaces"
                    : scopeLabel}
                </span>
                <Icon icon={ChevronDown} className={styles.previewIcon} />
              </Button>
            }
          />
          <MenuContent
            variant={variant === "columns" ? "compact" : undefined}
            align="start"
            aria-label={labels.spacesFor(title)}
          >
            <MenuCheckboxItem
              value=""
              checked={!scope.length}
              onCheckedChange={() => {
                onScope([]);
              }}
              closeOnSelect
            >
              <MenuItemIndicator keepMounted />
              {labels.allSpaces}
            </MenuCheckboxItem>
            {spaces.map(({ id, label }) => (
              <MenuCheckboxItem
                key={id}
                value={id}
                checked={scope.includes(id)}
                onCheckedChange={(selected) => {
                  onScope(
                    selected
                      ? [...scope, id]
                      : scope.filter((space) => space !== id),
                  );
                }}
              >
                <MenuItemIndicator keepMounted />
                {label}
              </MenuCheckboxItem>
            ))}
          </MenuContent>
        </Menu>
      )}
      {variant === "columns" && scope.length > 0 && (
        <div className={styles.scopeChips}>
          {scope.map((id) => {
            const name = spaces.find((space) => space.id === id)?.label ?? id;
            return (
              <Button
                key={id}
                size="sm"
                trailingIcon={X}
                aria-label={`Clear space filter ${name} from ${title}`}
                onClick={(event) => {
                  event.currentTarget
                    .closest("[data-column-item]")
                    ?.querySelector<HTMLElement>("[aria-haspopup=menu]")
                    ?.focus({ preventScroll: true });
                  onScope(scope.filter((space) => space !== id));
                }}
              >
                {name}
              </Button>
            );
          })}
        </div>
      )}
      <IconButton
        icon={X}
        label={labels.remove(title)}
        size="sm"
        className={styles.remove}
        disabled={disabled}
        onClick={(event) => {
          onRemove(event.detail > 0);
        }}
      />
    </div>
  );
}
