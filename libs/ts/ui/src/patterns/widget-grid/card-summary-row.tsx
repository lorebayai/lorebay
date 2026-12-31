"use client";

import { ChevronRight, type LucideIcon } from "lucide-react";
import {
  Children,
  isValidElement,
  type MouseEventHandler,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import css from "./card-summary-row.module.css";

export type CardSummaryFactTone = "default" | "danger" | "success" | "muted";

export interface CardSummaryRowProps {
  id?: string;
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
  id,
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
  const showDot =
    Boolean(fact) && (factTone === "danger" || factTone === "success");
  const content = (
    <>
      <span className={css.main}>
        <span className={css.iconTile} aria-hidden="true">
          <Icon icon={icon} size="md" className={css.icon} />
        </span>
        <span className={css.label} dir="auto">
          {label}
        </span>
      </span>
      {(fact || interactive) && (
        <span className={css.end}>
          {fact && (
            <span className={css.factWrap}>
              {showDot && (
                <span
                  className={css.dot}
                  data-tone={factTone}
                  aria-hidden="true"
                />
              )}
              <span className={css.fact} data-tone={factTone} dir="auto">
                {fact}
              </span>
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
        id={id}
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
        id={id}
        type="button"
        disabled={disabled}
        onClick={onClick}
        className={cx(css.row, interactive && css.interactive, className)}
        data-slot="card-summary-row"
        data-layout-kind={layoutKind}
      >
        {content}
      </button>
    );
  }

  return (
    <div
      id={id}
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
  const items = Children.toArray(children);
  if (items.length === 0) return null;
  return (
    <ul
      className={cx(css.list, className)}
      aria-label={ariaLabel}
      data-slot="card-summary-list"
    >
      {items.map((child, index) => (
        <li
          key={isValidElement(child) && child.key != null ? child.key : index}
          className={css.item}
        >
          {child}
        </li>
      ))}
    </ul>
  );
}
