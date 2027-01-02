"use client";

import type { ReactNode } from "react";
import { cx } from "../../styles/cx";
import css from "./card-grid.module.css";

export interface CardGridProps {
  children: ReactNode;
  count: number;
  phone?: boolean;
  className?: string;
}

export function CardGrid({
  children,
  count,
  phone = false,
  className,
}: CardGridProps) {
  return (
    <div
      className={cx(css.root, className)}
      data-count={count}
      data-phone={phone || undefined}
    >
      <div className={css.grid}>{children}</div>
    </div>
  );
}

export function CardGridItem({
  children,
  className,
  hidden,
}: {
  children: ReactNode;
  className?: string;
  hidden?: boolean;
}) {
  return (
    <div hidden={hidden} className={cx(css.item, className)}>
      {children}
    </div>
  );
}
