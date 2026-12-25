"use client";

import { useTranslations } from "#translator";
import {
  Toolbar,
  ToolbarButton,
  ToolbarSeparator,
} from "@ui-sdk/react/toolbar";
import {
  ArrowDown,
  ArrowUp,
  Check,
  Ellipsis,
  Grid2X2,
  Plus,
  X,
} from "lucide-react";
import type { Translate } from "../../../messages";
import { Icon } from "../../icon";
import { DrawerTrigger } from "../../primitives/drawer";
import { IconButton } from "../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "../../primitives/menu";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "../phone-sheet";
import type { WidgetFrameDesktopSize, WidgetFrameSize } from "./widget-frame";
import styles from "./widget-frame.module.css";

export interface WidgetFrameMenuProps {
  order?: {
    value: string;
    options: readonly { value: string; label: string }[];
    onChange: (value: string) => void;
  };
  layout?: {
    onMove?: (direction: "up" | "down") => void;
    first?: boolean;
    last?: boolean;
    onResize?: (size: WidgetFrameDesktopSize) => void;
    sizes?: readonly WidgetFrameDesktopSize[];
  };
  remove?: { label: string; onRemove: () => void };
  onAddToHome?: () => void;
  disabled?: boolean;
  labels?: Partial<WidgetFrameMenuLabels>;
}

export interface WidgetFrameMenuLabels {
  /** Names the menu trigger and the menu from the widget's title. */
  options: (title: string) => string;
  order: string;
  addToHome: string;
  moveUp: string;
  moveDown: string;
  first: string;
  last: string;
  size: string;
  sizes: Record<WidgetFrameDesktopSize, string>;
}

export function widgetFrameMenuLabels(t: Translate): WidgetFrameMenuLabels {
  return {
    options: (title) => t("ui.patterns.widgetFrame.options", { title }),
    order: t("ui.patterns.widgetFrame.order"),
    addToHome: t("ui.patterns.widgetFrame.addToHome"),
    moveUp: t("ui.patterns.widgetFrame.moveUp"),
    moveDown: t("ui.patterns.widgetFrame.moveDown"),
    first: t("ui.patterns.widgetFrame.first"),
    last: t("ui.patterns.widgetFrame.last"),
    size: t("ui.patterns.widgetFrame.size"),
    sizes: {
      S: t("ui.patterns.widgetFrame.sizeSmall"),
      M: t("ui.patterns.widgetFrame.sizeMedium"),
      L: t("ui.patterns.widgetFrame.sizeLarge"),
    },
  };
}

const sizes = ["S", "M", "L"] as const;

export function WidgetFrameMenu({
  config: { order, layout, remove, onAddToHome, disabled, labels },
  size,
  title,
}: {
  config: WidgetFrameMenuProps;
  size: WidgetFrameSize;
  title: string;
}) {
  const t = useTranslations();
  const hasOrder = order != null && order.options.length > 0;
  const text = { ...widgetFrameMenuLabels(t), ...labels };
  const label = text.options(title);
  const trigger = <IconButton size="sm" label={label} icon={Ellipsis} />;

  if (size === "phone") {
    if (!hasOrder && !onAddToHome) return null;
    return (
      <PhoneSheet>
        <DrawerTrigger render={trigger} disabled={disabled} />
        <PhoneSheetContent
          className={styles.phoneMenu}
          initialFocus="auto"
          title={<VisuallyHidden>{label}</VisuallyHidden>}
        >
          <Toolbar
            className={styles.phoneActions}
            orientation="vertical"
            aria-label={label}
          >
            {hasOrder && (
              <>
                <p className={styles.phoneMenuLabel}>{text.order}</p>
                {order.options.map(({ value, label: optionLabel }) => (
                  <ToolbarButton
                    key={value}
                    render={<PhoneSheetAction />}
                    data-drawer-no-drag=""
                    aria-pressed={order.value === value}
                    onClick={() => {
                      order.onChange(value);
                    }}
                  >
                    <Icon
                      icon={Check}
                      className={
                        value !== order.value ? styles.unchecked : undefined
                      }
                    />
                    {optionLabel}
                  </ToolbarButton>
                ))}
              </>
            )}
            {hasOrder && onAddToHome && <ToolbarSeparator render={<hr />} />}
            {onAddToHome && (
              <ToolbarButton
                render={<PhoneSheetAction icon={Plus} />}
                data-drawer-no-drag=""
                onClick={onAddToHome}
              >
                {text.addToHome}
              </ToolbarButton>
            )}
          </Toolbar>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  const hasLayout = layout?.onMove != null || layout?.onResize != null;
  if (!hasOrder && !onAddToHome && !hasLayout && !remove) return null;

  return (
    <Menu presentation="popover">
      <MenuTrigger render={trigger} disabled={disabled} />
      <MenuContent
        aria-label={label}
        className={styles.menuContent}
        align="end"
        sideOffset={8}
      >
        {hasOrder && (
          <MenuGroup>
            <MenuGroupLabel>{text.order}</MenuGroupLabel>
            <MenuRadioGroup value={order.value} onValueChange={order.onChange}>
              {order.options.map(({ value, label: optionLabel }) => (
                <MenuRadioItem
                  key={value}
                  value={value}
                  label={optionLabel}
                  closeOnSelect
                >
                  <Icon
                    icon={Check}
                    className={
                      value !== order.value ? styles.unchecked : undefined
                    }
                  />
                  {optionLabel}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuGroup>
        )}
        {hasOrder && onAddToHome && <MenuSeparator />}
        {onAddToHome && (
          <MenuItem
            value="add-to-home"
            onSelect={() => {
              onAddToHome();
            }}
          >
            <Icon icon={Plus} />
            {text.addToHome}
          </MenuItem>
        )}
        {(hasOrder || onAddToHome) && hasLayout && <MenuSeparator />}
        {layout?.onMove && (
          <>
            <MenuItem
              value="move-up"
              label={text.moveUp}
              disabled={layout.first}
              onSelect={() => layout.onMove?.("up")}
            >
              <Icon icon={ArrowUp} />
              {text.moveUp}
              {layout.first && (
                <span className={styles.edge}>{text.first}</span>
              )}
            </MenuItem>
            <MenuItem
              value="move-down"
              label={text.moveDown}
              disabled={layout.last}
              onSelect={() => layout.onMove?.("down")}
            >
              <Icon icon={ArrowDown} />
              {text.moveDown}
              {layout.last && <span className={styles.edge}>{text.last}</span>}
            </MenuItem>
          </>
        )}
        {layout?.onResize && (
          <div className={styles.sizeRow}>
            <Icon icon={Grid2X2} />
            <span>{text.size}</span>
            <MenuRadioGroup
              aria-label={text.size}
              className={styles.sizes}
              value={size}
              onValueChange={(value) => {
                const choice = sizes.find((candidate) => candidate === value);
                if (choice) layout.onResize?.(choice);
              }}
            >
              {sizes.map((choice) => (
                <MenuRadioItem
                  key={choice}
                  value={choice}
                  aria-label={text.sizes[choice]}
                  className={styles.sizeOption}
                  disabled={layout.sizes?.includes(choice) === false}
                  closeOnSelect
                >
                  {choice}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </div>
        )}
        {(hasOrder || onAddToHome || hasLayout) && remove && <MenuSeparator />}
        {remove && (
          <MenuItem
            value="remove"
            label={remove.label}
            onSelect={() => {
              remove.onRemove();
            }}
          >
            <Icon icon={X} />
            {remove.label}
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
}
