"use client";

import { useTranslations } from "#translator";
import { ChevronDown, X } from "lucide-react";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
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
  phone,
  onRemove,
}: {
  item: WidgetGridItem;
  variant?: "columns";
  phone?: boolean;
  title: string;
  labels: WidgetGridLabels;
  allowedSizes: readonly WidgetGridItem["size"][];
  spaces: readonly { id: string; label: string }[];
  disabled: boolean;
  onResize: (size: WidgetGridItem["size"]) => void;
  onScope: (scope: readonly string[]) => void;
  onRemove?: (pointer: boolean) => void;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const columnSizes = {
    S: t("ui.widgetPatterns.widgetGrid.columnSizeSmall"),
    M: t("ui.widgetPatterns.widgetGrid.columnSizeMedium"),
    L: t("ui.widgetPatterns.widgetGrid.columnSizeLarge"),
  };
  const scope = item.scope ?? [];
  // A space the reader left has no name here, so it is never shown by its ID.
  const known = scope.filter((id) => spaces.some((space) => space.id === id));
  const first = spaces.find(({ id }) => id === known[0])?.label;
  const scopeLabel = !first ? (
    scope.length ? (
      labels.otherSpaces
    ) : (
      labels.allSpaces
    )
  ) : known.length > 1 ? (
    t.rich("ui.widgetPatterns.widgetGrid.scopeMoreRich", {
      first,
      count: number(known.length - 1, { useGrouping: false }),
      v: (chunks) => <bdi>{chunks}</bdi>,
    })
  ) : (
    <bdi>{first}</bdi>
  );
  const accessibleScopeLabel = !first
    ? scope.length
      ? labels.otherSpaces
      : labels.allSpaces
    : known.length > 1
      ? t("ui.widgetPatterns.widgetGrid.scopeMore", {
          first: `\u2068${first}\u2069`,
          count: number(known.length - 1, { useGrouping: false }),
        })
      : `\u2068${first}\u2069`;
  return (
    <div
      className={styles.widgetControls}
      data-variant={variant}
      data-phone={phone ? "" : undefined}
    >
      {allowedSizes.length > 0 && (
        <SegmentedControl
          className={cx(styles.sizes, phone && styles.phoneSizes)}
          size={phone ? "touch" : undefined}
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
      )}
      {spaces.length > 0 && (
        <Menu
          presentation={
            phone ? "sheet" : variant === "columns" ? "popover" : undefined
          }
        >
          <MenuTrigger
            render={
              <Button
                variant="ghost"
                size={phone ? "touch" : "sm"}
                className={cx(styles.scope, phone && styles.phoneScope)}
                aria-label={t("ui.widgetPatterns.widgetGrid.spacesForLabel", {
                  label: labels.spacesFor(title),
                  scope:
                    variant === "columns" && scope.length
                      ? t("ui.widgetPatterns.widgetGrid.spacesWithScope", {
                          scope: accessibleScopeLabel,
                        })
                      : accessibleScopeLabel,
                })}
                disabled={disabled}
              >
                <span>
                  {variant === "columns" && scope.length
                    ? t("ui.widgetPatterns.widgetGrid.spaces")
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
      {(variant === "columns" || phone) && known.length > 0 && (
        <div className={cx(styles.scopeChips, phone && styles.phoneChips)}>
          {known.map((id) => {
            const name = spaces.find((space) => space.id === id)?.label ?? id;
            return (
              <Button
                key={id}
                size={phone ? "touch" : "sm"}
                trailingIcon={X}
                aria-label={t("ui.widgetPatterns.widgetGrid.clearSpaceFilter", {
                  space: `\u2068${name}\u2069`,
                  widget: title,
                })}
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
      {onRemove && (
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
      )}
    </div>
  );
}
