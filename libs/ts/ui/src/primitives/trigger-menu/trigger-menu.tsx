"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  TriggerMenu as UiTriggerMenu,
  TriggerMenuContent as UiTriggerMenuContent,
  TriggerMenuEmpty as UiTriggerMenuEmpty,
  TriggerMenuInput as UiTriggerMenuInput,
  TriggerMenuItem as UiTriggerMenuItem,
  TriggerMenuList as UiTriggerMenuList,
  TriggerMenuSeparator as UiTriggerMenuSeparator,
  TriggerMenuStatus as UiTriggerMenuStatus,
  type TriggerMenuProps,
} from "@ui-sdk/react/trigger-menu";
import {
  createContext,
  useContext,
  useState,
  type ComponentProps,
  type PointerEvent,
} from "react";
import { cx } from "../../styles/cx";
import { partClassName } from "../../styles/part-class-name";
import styles from "./trigger-menu.module.css";

export type { TriggerMenuProps };

const InstantMotion = createContext(false);

export function TriggerMenu<Value = string>({
  autoHighlight = true,
  loop = true,
  onOpenChange,
  ...props
}: TriggerMenuProps<Value>) {
  const [instant, setInstant] = useState(false);
  return (
    <InstantMotion.Provider value={instant}>
      <UiTriggerMenu
        {...props}
        autoHighlight={autoHighlight}
        loop={loop}
        onOpenChange={(open, details) => {
          onOpenChange?.(open, details);
          if (!details.canceled) {
            setInstant(
              details.source === "keyboard" ||
                details.reason === "input-change" ||
                details.reason === "item-press",
            );
          }
        }}
      />
    </InstantMotion.Provider>
  );
}

export type TriggerMenuContentProps = Omit<
  ComponentProps<typeof UiTriggerMenuContent>,
  "className"
> & {
  className?: string;
  variant?: "default" | "phone";
};

export function TriggerMenuContent({
  className,
  variant = "default",
  side = "top",
  align = "start",
  sideOffset = 6,
  alignOffset = variant === "phone" ? 0 : -8,
  collisionPadding = 8,
  ...props
}: TriggerMenuContentProps) {
  const instant = useContext(InstantMotion);
  return (
    <UiTriggerMenuContent
      {...props}
      className={cx(styles.content, className)}
      data-variant={variant}
      data-instant={instant ? "" : undefined}
      side={side}
      align={align}
      sideOffset={sideOffset}
      alignOffset={alignOffset}
      collisionPadding={collisionPadding}
    />
  );
}

export type TriggerMenuInputProps = Omit<
  ComponentProps<typeof UiTriggerMenuInput>,
  "className"
> & { className?: string };

export function TriggerMenuInput({
  className,
  ...props
}: TriggerMenuInputProps) {
  return (
    <UiTriggerMenuInput {...props} className={cx(styles.input, className)} />
  );
}

export type TriggerMenuListProps = Omit<
  ComponentProps<typeof UiTriggerMenuList>,
  "className"
> & { className?: string };

export function TriggerMenuList({ className, ...props }: TriggerMenuListProps) {
  return (
    <UiTriggerMenuList {...props} className={cx(styles.list, className)} />
  );
}

export type TriggerMenuItemProps<Value = string> = Omit<
  ComponentProps<typeof UiTriggerMenuItem<Value>>,
  "className"
> & {
  className?: string;
  variant?: "default" | "multiline";
};

export function TriggerMenuItem<Value = string>({
  className,
  variant = "default",
  ...props
}: TriggerMenuItemProps<Value>) {
  return (
    <UiTriggerMenuItem<Value>
      {...props}
      className={cx(styles.item, className)}
      data-variant={variant}
    />
  );
}

export type TriggerMenuUnavailableProps = PartProps<"div"> & {
  variant?: "default" | "multiline";
};

/** Shows an unavailable option without adding it to the arrow-key sequence. */
export function TriggerMenuUnavailable({
  className,
  variant = "default",
  render,
  ...props
}: TriggerMenuUnavailableProps) {
  return renderElement(
    "div",
    mergeProps(props, {
      className: partClassName(styles.item, className),
      role: "option",
      "aria-disabled": true,
      "aria-selected": false,
      "data-variant": variant,
      onPointerDown(event: PointerEvent) {
        event.preventDefault();
      },
    }),
    render,
  );
}

export type TriggerMenuLabelProps = PartProps<"div">;

export function TriggerMenuLabel({
  className,
  render,
  ...props
}: TriggerMenuLabelProps) {
  return renderElement(
    "div",
    mergeProps({ className: partClassName(styles.label, className) }, props),
    render,
  );
}

export type TriggerMenuEmptyProps = Omit<
  ComponentProps<typeof UiTriggerMenuEmpty>,
  "className"
> & { className?: string };

export function TriggerMenuEmpty({
  className,
  ...props
}: TriggerMenuEmptyProps) {
  return (
    <UiTriggerMenuEmpty {...props} className={cx(styles.empty, className)} />
  );
}

export type TriggerMenuSeparatorProps = Omit<
  ComponentProps<typeof UiTriggerMenuSeparator>,
  "className"
> & { className?: string };

export function TriggerMenuSeparator({
  className,
  ...props
}: TriggerMenuSeparatorProps) {
  return (
    <UiTriggerMenuSeparator
      {...props}
      className={cx(styles.separator, className)}
    />
  );
}

export type TriggerMenuStatusProps = Omit<
  ComponentProps<typeof UiTriggerMenuStatus>,
  "className"
> & { className?: string };

export function TriggerMenuStatus({
  className,
  ...props
}: TriggerMenuStatusProps) {
  return (
    <UiTriggerMenuStatus {...props} className={cx(styles.status, className)} />
  );
}
