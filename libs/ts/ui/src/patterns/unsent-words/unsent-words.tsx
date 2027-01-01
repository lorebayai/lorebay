"use client";

import { useTranslations } from "#translator";
import { useRef } from "react";
import { Button } from "../../primitives/button";
import { CopyButton } from "../../primitives/copy-button";
import { cx } from "../../styles/cx";
import css from "./unsent-words.module.css";

export type UnsentWordsProps = {
  /** Typed words that were never sent from this page; blank or whitespace renders nothing. */
  words: string;
  /** Optional question label when more than one unsent answer is shown. */
  title?: string;
  /** Optional dismiss handler shown beside Copy. */
  onDismiss?: () => void;
  phone?: boolean;
  scrollable?: boolean;
  className?: string;
};

/** Keeps unsent text selectable with Copy after its input leaves the page. */
export function UnsentWords({
  words,
  title,
  onDismiss,
  phone,
  scrollable,
  className,
}: UnsentWordsProps) {
  const t = useTranslations();
  const textRef = useRef<HTMLParagraphElement>(null);
  if (!words.trim()) return null;
  return (
    <div
      className={cx(css.root, className)}
      data-unsent-words=""
      data-phone={phone || undefined}
    >
      {title && (
        <p className={css.title} dir="auto">
          {title}
        </p>
      )}
      <p className={css.label}>{t("ui.patterns.unsentWords.notSent")}</p>
      <p
        ref={textRef}
        className={css.text}
        dir="auto"
        data-scrollable={scrollable || undefined}
        tabIndex={scrollable ? 0 : undefined}
      >
        {words}
      </p>
      <div className={css.actions}>
        <CopyButton
          text={words}
          selectionRef={textRef}
          size={phone ? "touch" : "sm"}
          variant="secondary"
        />
        {onDismiss && (
          <Button
            variant="ghost"
            size={phone ? "touch" : "sm"}
            onClick={onDismiss}
          >
            {t("ui.patterns.unsentWords.dismiss")}
          </Button>
        )}
      </div>
    </div>
  );
}
