"use client";

import { ChevronRight, type LucideIcon } from "lucide-react";
import { Children, isValidElement, type MouseEventHandler, type ReactNode } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import css from "./card-summary-row.module.css";

export type CardSummaryFactTone = "default" | "danger" | "muted";

export interface CardSummaryRowProps {
  icon: LucideIcon;
  label: string;
  fact?: string;
  factTone?: CardSummaryFactTone;
  href?: string;
  onClick?: MouseEventHandler<HTMLElement>;
  disabled?: boolean;
  className?: string;
  "data-layout-kind"?: string;
}

export function CardSummaryRow({
  icon,
  label,
  fact,
  factTone = "muted",
  href,
  onClick,
  disabled = false,
  className,
  "data-layout-kind": layoutKind,
}: CardSummaryRowProps) {
  const interactive = Boolean((href || onClick) && !disabled);
  const content = (
    <>
      <span className={css.main}>
        <Icon icon={icon} size="md" className={css.icon} />
        <span className={css.label} dir="auto">
          {label}
        </span>
      </span>
      {(fact || interactive) && (
        <span className={css.end}>
          {fact && (
            <span className={css.fact} data-tone={factTone} dir="auto">
              {fact}
            </span>
          )}
          {interactive && (
            <Icon icon={ChevronRight} size="sm" className={css.chevron} />
          )}
        </span>
      )}
    </>
  );

  if (href && !disabled) {
    return (
      <a
        href={href}
        onClick={onClick}
        className={cx(css.row, css.interactive, className)}
        data-slot="card-summary-row"
        data-layout-kind={layoutKind}
      >
        {content}
      </a>
    );
  }

  if (onClick) {
    return (
      <button
        type="button"
        disabled={disabled}
        aria-disabled={disabled || undefined}
        onClick={onClick}
        className={cx(css.row, css.interactive, className)}
        data-slot="card-summary-row"
        data-layout-kind={layoutKind}
      >
        {content}
      </button>
    );
  }

  return (
    <div
      className={cx(css.row, className)}
      data-slot="card-summary-row"
      data-layout-kind={layoutKind}
    >
      {content}
    </div>
  );
}

export function CardSummaryList({
  children,
  className,
  "aria-label": ariaLabel,
}: {
  children: ReactNode;
  className?: string;
  "aria-label"?: string;
}) {
  const items = Children.toArray(children).filter(
    (child) => child !== null && child !== undefined && typeof child !== "boolean",
  );
  if (items.length === 0) return null;
  return (
    <ul
      className={cx(css.list, className)}
      aria-label={ariaLabel}
      data-slot="card-summary-list"
    >
      {items.map((child, index) => (
        <li
          key={
            isValidElement(child) && child.key != null ? child.key : index
          }
          className={css.item}
        >
          {child}
        </li>
      ))}
    </ul>
  );
}
