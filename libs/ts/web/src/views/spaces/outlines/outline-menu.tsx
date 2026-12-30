"use client";

import type { ReactNode } from "react";
import css from "./outline-menu.module.css";

export function OutlineActionRow({
  action,
  children,
}: {
  action?: ReactNode;
  children: ReactNode;
}) {
  if (!action) return children;
  return (
    <div className={css.row}>
      <div className={css.main}>{children}</div>
      {action}
    </div>
  );
}
