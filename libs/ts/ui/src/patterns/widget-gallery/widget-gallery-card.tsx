"use client";

import { useTranslations } from "#translator";
import { Check, Plus } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "../../primitives/button";
import styles from "./widget-gallery-card.module.css";

export type WidgetGalleryCardProps = {
  title: string;
  description?: string;
  preview: ReactNode;
  /** Omit when the preview already prints the widget's name. */
  heading?: boolean;
  added?: boolean;
  disabled?: boolean;
  describedBy?: string;
  addAriaLabel: string;
  addedAriaLabel: string;
  onAdd: () => void;
};

export function WidgetGalleryCard({
  title,
  description,
  preview,
  heading = true,
  added = false,
  disabled,
  describedBy,
  addAriaLabel,
  addedAriaLabel,
  onAdd,
}: WidgetGalleryCardProps) {
  const t = useTranslations();
  return (
    <article className={styles.card} aria-label={title}>
      <div className={styles.picture} aria-hidden="true" inert>
        <div className={styles.pictureScale}>{preview}</div>
      </div>
      <div className={styles.copy} data-heading={heading || undefined}>
        {heading && <h4>{title}</h4>}
        {description && <p>{description}</p>}
        <Button
          size="sm"
          className={styles.add}
          leadingIcon={added ? Check : Plus}
          aria-label={added ? addedAriaLabel : addAriaLabel}
          aria-describedby={describedBy}
          disabled={disabled || added}
          focusableWhenDisabled
          onClick={onAdd}
        >
          {added
            ? t("ui.widgetPatterns.widgetGallery.added")
            : t("ui.widgetPatterns.widgetGallery.add")}
        </Button>
      </div>
    </article>
  );
}
