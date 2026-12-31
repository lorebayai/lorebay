import type { ReactNode } from "react";
import { Mark } from "./frame";
import css from "./phone-task-screen.module.css";

/** Full-height phone layout with centered primary content and a thumb-first foot. */
export function PhoneTaskScreen({
  center,
  foot,
  align = "center",
  inert,
}: {
  center: ReactNode;
  foot: ReactNode;
  align?: "center" | "start";
  inert?: boolean;
}) {
  return (
    <div className={css.screen} inert={inert} aria-hidden={inert || undefined}>
      <div className={align === "start" ? css.start : css.center}>{center}</div>
      <div className={css.foot}>{foot}</div>
    </div>
  );
}

/** Agent mark with actor line and space subtitle used on phone task and review headers. */
export function PhoneAskHeader({
  name,
  bareName,
  harness,
  title,
  subtitle,
  markSize = "lg",
}: {
  name: string;
  bareName?: string;
  harness?: string;
  title: ReactNode;
  subtitle: ReactNode;
  markSize?: "lg" | "xl";
}) {
  return (
    <div className={css.identity}>
      <Mark name={name} bareName={bareName} harness={harness} size={markSize} />
      <div className={css.identityText}>
        <strong>{title}</strong>
        <span>{subtitle}</span>
      </div>
    </div>
  );
}
