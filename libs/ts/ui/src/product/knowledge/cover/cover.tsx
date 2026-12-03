import type { ReactNode } from "react";
import { cx } from "../../../styles/cx";
import { coverColors } from "./cover-colors";
import styles from "./cover.module.css";

export type CoverHue =
  | "rules"
  | "brand"
  | "customers"
  | "launch"
  | "pricing"
  | "support"
  | "sales"
  | "dispatch"
  | "contracts";

export interface CoverProps {
  title: string;
  note?: string;
  fullNote?: string;
  hue: CoverHue;
  children?: ReactNode;
  variant?: "entry" | "folder" | "empty";
}

export function Cover({
  title,
  note,
  fullNote,
  hue,
  children,
  variant = "folder",
}: CoverProps) {
  return (
    <header
      className={cx(styles.cover, coverColors(hue))}
      data-slot="knowledge-cover"
      data-variant={variant}
    >
      <div>
        {note && (
          <p data-short={Boolean(fullNote) || undefined} title={fullNote}>
            {note}
          </p>
        )}
        <h2>{title}</h2>
      </div>
      {children}
    </header>
  );
}
