"use client";

import { Toolbar, ToolbarButton } from "@ui-sdk/react/toolbar";
import type { ComponentProps, ReactNode } from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Button, type ButtonProps } from "../../primitives/button";
import { cx } from "../../styles/cx";
import { OutcomeLine, type WriteOutcome } from "../outcome-line";
import styles from "./bulk-action-bar.module.css";

export interface BulkActionBarLabels {
  /** The selection count, given the formatted count. */
  selected: (count: ReactNode) => ReactNode;
  /** Announced when the selection empties. */
  cleared: string;
  cancel: string;
  /** The phone header while nothing is selected. */
  selectItems: string;
  selectAll: string;
  selectNone: string;
}

export type BulkActionBarProps = Omit<
  ComponentProps<typeof Toolbar>,
  "children" | "className"
> & {
  className?: string;
  selectedCount: number;
  /** Render each button as a BulkAction, or a menu trigger through ui-sdk ToolbarButton. */
  actions: ReactNode;
  labels?: Partial<BulkActionBarLabels>;
} & (
    | {
        variant?: "docked";
        completion?: string;
        /** Says above the bar's actions how one of them failed. */
        outcome?: WriteOutcome;
      }
    | {
        variant: "phone";
        children: ReactNode;
        allSelected: boolean;
        onCancel: () => void;
        onToggleAll: () => void;
      }
  );

/** A button of the bar, which the arrow keys reach. */
export function BulkAction({ disabled, ...props }: ButtonProps) {
  // The toolbar item needs `disabled` itself to keep focus and the arrow keys when it turns off.
  return <ToolbarButton disabled={disabled} render={<Button {...props} />} />;
}

export function BulkActionBar({
  className,
  selectedCount,
  actions,
  labels: customLabels,
  ...props
}: BulkActionBarProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const labels: BulkActionBarLabels = {
    selected: (value) =>
      t.rich("ui.patterns.bulkActionBar.selected", {
        count: selectedCount,
        value: () => value,
      }),
    cleared: t("ui.patterns.bulkActionBar.cleared"),
    cancel: t("ui.patterns.bulkActionBar.cancel"),
    selectItems: t("ui.patterns.bulkActionBar.selectItems"),
    selectAll: t("ui.patterns.bulkActionBar.selectAll"),
    selectNone: t("ui.patterns.bulkActionBar.selectNone"),
    ...customLabels,
  };
  const count = number(selectedCount);
  const actionsLabel = t("ui.patterns.bulkActionBar.actions");

  if (props.variant === "phone") {
    const {
      variant,
      children,
      allSelected,
      onCancel,
      onToggleAll,
      ...toolbar
    } = props;
    return (
      <div className={cx(styles.phone, className)} data-variant={variant}>
        <div className={styles.phoneHeader}>
          <Button variant="ghost" onClick={onCancel}>
            {labels.cancel}
          </Button>
          <strong role="status">
            {selectedCount ? labels.selected(count) : labels.selectItems}
          </strong>
          <Button variant="ghost" onClick={onToggleAll}>
            {allSelected ? labels.selectNone : labels.selectAll}
          </Button>
        </div>
        <div className={styles.phoneBody}>{children}</div>
        <Toolbar
          aria-label={actionsLabel}
          {...toolbar}
          className={styles.phoneActions}
        >
          {actions}
        </Toolbar>
      </div>
    );
  }

  const { variant = "docked", completion, outcome, ...toolbarProps } = props;
  const active = selectedCount > 0 || Boolean(completion);
  const bar = (
    <Toolbar
      aria-label={actionsLabel}
      {...toolbarProps}
      className={styles.bar}
      inert={!active}
      aria-hidden={!active || undefined}
      data-complete={completion ? "" : undefined}
    >
      <OutcomeLine className={styles.outcome} outcome={outcome} />
      <span className={styles.count}>
        {completion ??
          labels.selected(<span className={styles.quantity}>{count}</span>)}
      </span>
      {actions}
    </Toolbar>
  );

  return (
    <div
      className={cx(styles.root, className)}
      data-variant={variant}
      data-active={active ? "" : undefined}
    >
      <span className={styles.announcement} role="status">
        {completion ?? (active ? labels.selected(count) : labels.cleared)}
      </span>
      <div className={styles.clip}>{bar}</div>
    </div>
  );
}
