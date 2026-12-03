"use client";

import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import { ChevronRight } from "lucide-react";
import type { ComponentProps, ReactNode, Ref } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import styles from "./fold-row.module.css";

export type FoldRowProps = Omit<
  ComponentProps<typeof Collapsible>,
  "className" | "children"
> & {
  className?: string;
  variant?: "inline" | "header" | "panel";
  label: ReactNode;
  count?: ReactNode;
  leading?: ReactNode;
  action?: ReactNode;
  children?: ReactNode;
  triggerRef?: Ref<HTMLButtonElement>;
};

export function FoldRow({
  action,
  children,
  className,
  count,
  disabled,
  label,
  leading,
  triggerRef,
  variant = "inline",
  ...props
}: FoldRowProps) {
  return (
    <Collapsible
      {...props}
      className={cx(styles.root, className)}
      data-variant={variant}
      disabled={disabled}
    >
      <div className={styles.header}>
        <CollapsibleTrigger
          {...nativeFocusOriginProps}
          className={styles.trigger}
          ref={triggerRef}
          render={(triggerProps) => (
            <button {...triggerProps} type="button" disabled={disabled} />
          )}
        >
          {!disabled && <Icon icon={ChevronRight} className={styles.chevron} />}
          {leading}
          <span className={styles.label}>
            {label}
            {count != null && (
              <>
                {" "}
                <span className={styles.count}>· {count}</span>
              </>
            )}
          </span>
        </CollapsibleTrigger>
        {action != null && <div className={styles.action}>{action}</div>}
      </div>
      <CollapsiblePanel
        className={styles.panel}
        keepMounted
        render={(panelProps, { open }) => (
          <div
            {...panelProps}
            inert={!open}
            aria-hidden={open ? undefined : true}
          />
        )}
      >
        <div className={styles.content}>{children}</div>
      </CollapsiblePanel>
    </Collapsible>
  );
}
