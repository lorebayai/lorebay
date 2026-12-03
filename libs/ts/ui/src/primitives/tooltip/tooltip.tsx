"use client";

import {
  Tooltip as UiTooltip,
  TooltipTrigger as UiTooltipTrigger,
  TooltipContent as UiTooltipContent,
} from "@ui-sdk/react/tooltip";
import {
  createContext,
  type ComponentProps,
  useContext,
  useState,
  useSyncExternalStore,
} from "react";
import { cx } from "../../styles/cx";
import { tooltipDelayMs } from "../../styles/tokens";
import styles from "./tooltip.module.css";

export type TooltipProps = ComponentProps<typeof UiTooltip>;

const OpenedByFocus = createContext(false);

export function Tooltip({
  delay = tooltipDelayMs,
  onOpenChange,
  ...props
}: TooltipProps) {
  const [openedByFocus, setOpenedByFocus] = useState(false);

  return (
    <OpenedByFocus.Provider value={openedByFocus}>
      <UiTooltip
        {...props}
        delay={delay}
        onOpenChange={(open, details) => {
          onOpenChange?.(open, details);
          if (open && !details.canceled) {
            setOpenedByFocus(details.reason === "trigger-focus");
          }
        }}
      />
    </OpenedByFocus.Provider>
  );
}

export type TooltipTriggerProps = Omit<
  ComponentProps<typeof UiTooltipTrigger>,
  "className"
> & { className?: string };

export function TooltipTrigger({ className, ...props }: TooltipTriggerProps) {
  return (
    <UiTooltipTrigger {...props} className={cx(styles.trigger, className)} />
  );
}

export type TooltipContentProps = Omit<
  ComponentProps<typeof UiTooltipContent>,
  "className"
> & { className?: string };

const subscribeToNothing = () => () => {};

function useDocumentBody() {
  return useSyncExternalStore(
    subscribeToNothing,
    () => document.body,
    () => null,
  );
}

export function TooltipContent({
  className,
  align = "start",
  container,
  ...props
}: TooltipContentProps) {
  const body = useDocumentBody();

  return (
    <UiTooltipContent
      // Server HTML holds the tip in place until hydration moves it to the body; a span stays valid inside a paragraph.
      render={<span />}
      {...props}
      container={container === undefined ? body : container}
      align={align}
      className={cx(styles.content, className)}
      data-focus={useContext(OpenedByFocus) || undefined}
    />
  );
}
