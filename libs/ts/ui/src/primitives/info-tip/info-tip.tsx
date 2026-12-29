"use client";

import { createPopoverController } from "@ui-sdk/react/popover";
import { Info } from "lucide-react";
import { useId, useRef, useState } from "react";
import { Icon } from "../../icon";
import { Button } from "../button";
import { IconButton } from "../icon-button";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
  type PopoverProps,
} from "../popover";
import { useOpensAsSheet } from "../popover/use-opens-as-sheet";
import styles from "./info-tip.module.css";

export type InfoTipProps = Pick<
  PopoverProps,
  | "defaultOpen"
  | "open"
  | "onOpenChange"
  | "onOpenChangeComplete"
  | "presentation"
> & {
  label: string;
  hideLabel?: boolean;
  triggerLabel: string;
  description: string;
  action?: { label: string; onClick: () => void };
  disabled?: boolean;
};

export function InfoTip({
  label,
  hideLabel,
  triggerLabel,
  description,
  action,
  disabled,
  presentation = "auto",
  onOpenChange,
  ...props
}: InfoTipProps) {
  const [controller] = useState(() => createPopoverController());
  const trigger = useRef<HTMLButtonElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const actionButton = useRef<HTMLButtonElement>(null);
  const descriptionId = useId();
  const finalSpace = label.lastIndexOf(" ") + 1;
  const opensAsSheet = useOpensAsSheet(presentation);

  return (
    <Popover
      {...props}
      controller={controller}
      presentation={presentation}
      openOnHover={!opensAsSheet}
      delay={300}
      closeDelay={150}
      onOpenChange={(open, details) => {
        if (
          !open &&
          details.reason === "trigger-press" &&
          details.source === "keyboard" &&
          content.current?.dataset.presentation === "popover" &&
          actionButton.current
        ) {
          details.cancel();
          actionButton.current.focus();
          return;
        }
        onOpenChange?.(open, details);
      }}
    >
      <span className={styles.label}>
        {!hideLabel && label.slice(0, finalSpace)}
        <span className={styles.lastWord}>
          {!hideLabel && label.slice(finalSpace)}
          <PopoverTrigger
            className={styles.trigger}
            ref={trigger}
            aria-describedby={descriptionId}
            disabled={disabled}
            render={<IconButton icon={Info} label={triggerLabel} />}
            onKeyDownCapture={(event) => {
              if (
                !action &&
                event.key === "Tab" &&
                content.current?.dataset.presentation === "popover"
              ) {
                controller.close({ event: event.nativeEvent });
              }
            }}
            onFocus={(event) => {
              if (
                !disabled &&
                !opensAsSheet &&
                event.currentTarget.matches(":focus-visible") &&
                !content.current?.contains(event.relatedTarget) &&
                !controller.isOpen()
              ) {
                controller.setOpen(true, {
                  event: event.nativeEvent,
                  reason: "trigger-press",
                });
              }
            }}
          >
            <Icon icon={Info} className={styles.icon} />
          </PopoverTrigger>
        </span>
      </span>
      <span id={descriptionId} hidden>
        {description}
      </span>
      <PopoverContent
        className={styles.content}
        ref={content}
        render={<span />}
        aria-label={triggerLabel}
        align="start"
        sideOffset={6}
        initialFocus={opensAsSheet ? "auto" : "none"}
        finalFocus={() => trigger.current}
      >
        <PopoverTitle className={styles.title} render={<span />}>
          {label}
        </PopoverTitle>
        <PopoverDescription className={styles.description} render={<span />}>
          {description}
        </PopoverDescription>
        {action && (
          <PopoverClose
            className={styles.action}
            ref={actionButton}
            render={<Button variant="secondary" size="touch" />}
            onClick={action.onClick}
          >
            {action.label}
          </PopoverClose>
        )}
      </PopoverContent>
    </Popover>
  );
}
