"use client";
import {
  Accordion as UiAccordion,
  AccordionItem as UiAccordionItem,
  AccordionHeader as UiAccordionHeader,
  AccordionTrigger as UiAccordionTrigger,
  AccordionPanel as UiAccordionPanel,
} from "@ui-sdk/react/accordion";
import { mergeProps } from "@ui-sdk/react/primitive";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import type { ComponentProps } from "react";
import { cx } from "../../styles/cx";
import styles from "./accordion.module.css";
import { ChevronDown } from "lucide-react";
import { Icon } from "../../icon";
export type AccordionProps = Omit<
  ComponentProps<typeof UiAccordion>,
  "className"
> & { className?: string };
export function Accordion({ className, ...props }: AccordionProps) {
  return <UiAccordion {...props} className={cx(styles.accordion, className)} />;
}
export type AccordionItemProps = Omit<
  ComponentProps<typeof UiAccordionItem>,
  "className"
> & { className?: string };
export function AccordionItem({ className, ...props }: AccordionItemProps) {
  return <UiAccordionItem {...props} className={cx(styles.item, className)} />;
}
export type AccordionHeaderProps = Omit<
  ComponentProps<typeof UiAccordionHeader>,
  "className"
> & { className?: string };
export function AccordionHeader({ className, ...props }: AccordionHeaderProps) {
  return (
    <UiAccordionHeader {...props} className={cx(styles.header, className)} />
  );
}
export type AccordionTriggerProps = Omit<
  ComponentProps<typeof UiAccordionTrigger>,
  "className"
> & { className?: string };
export function AccordionTrigger({
  className,
  children,
  ...props
}: AccordionTriggerProps) {
  return (
    <UiAccordionTrigger
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.trigger, className)}
    >
      {(state) => (
        <>
          <span className={styles.label}>
            {typeof children === "function" ? children(state) : children}
          </span>
          <Icon icon={ChevronDown} className={styles.chevron} />
        </>
      )}
    </UiAccordionTrigger>
  );
}
export type AccordionPanelProps = Omit<
  ComponentProps<typeof UiAccordionPanel>,
  "className"
> & { className?: string };
export function AccordionPanel({ className, ...props }: AccordionPanelProps) {
  return (
    <UiAccordionPanel {...props} className={cx(styles.panel, className)} />
  );
}
