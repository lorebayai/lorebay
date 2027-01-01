import type { MouseEvent, ReactNode } from "react";
import { ArrowLeft } from "lucide-react";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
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
  titleNode?: ReactNode;
  phoneBack?: {
    label: string;
    name?: string;
    iconOnly?: boolean;
    href?: string;
    onBack: (event: MouseEvent<HTMLElement>) => void;
  };
  note?: string;
  fullNote?: string;
  hue: CoverHue;
  children?: ReactNode;
  variant?: "entry" | "folder";
}

export function Cover({
  title,
  titleNode,
  phoneBack,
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
      <div
        className={styles.inner}
        data-back={phoneBack ? "" : undefined}
        data-back-icon-only={phoneBack?.iconOnly || undefined}
      >
        {phoneBack &&
          (phoneBack.iconOnly ? (
            <IconButton
              className={styles.backIcon}
              size="touch"
              icon={ArrowLeft}
              label={phoneBack.name ?? phoneBack.label}
              render={phoneBack.href ? <a href={phoneBack.href} /> : undefined}
              onClick={phoneBack.onBack}
            />
          ) : (
            <Button
              className={styles.back}
              variant="ghost"
              size="touch"
              leadingIcon={ArrowLeft}
              aria-label={phoneBack.name}
              render={phoneBack.href ? <a href={phoneBack.href} /> : undefined}
              onClick={phoneBack.onBack}
            >
              {phoneBack.label}
            </Button>
          ))}
        <div
          className={styles.title}
          data-long={Array.from(title).length > 40 || undefined}
        >
          {note && (
            <p
              dir="auto"
              data-short={Boolean(fullNote) || undefined}
              title={fullNote ?? note}
            >
              {note}
            </p>
          )}
          {titleNode ?? (
            <h2 dir="auto" tabIndex={-1}>
              {title}
            </h2>
          )}
        </div>
        {children}
      </div>
    </header>
  );
}
