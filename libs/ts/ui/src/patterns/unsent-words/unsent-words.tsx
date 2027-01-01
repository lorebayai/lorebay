"use client";

import { useTranslations } from "#translator";
import { useCallback, useRef } from "react";
import { Button } from "../../primitives/button";
import { CopyButton } from "../../primitives/copy-button";
import { DialogFooter } from "../../primitives/dialog";
import {
  scrollFadeClass,
  useBlockScrollFade,
} from "../../primitives/scroll-area";
import { cx } from "../../styles/cx";
import css from "./unsent-words.module.css";

export type UnsentWordsProps = {
  /** Typed words that were never sent from this page; blank or whitespace renders nothing. */
  words: string;
  /** Optional question label when more than one unsent answer is shown. */
  title?: string;
  /** Optional dismiss handler shown beside Copy. */
  onDismiss?: () => void;
  copyInHeading?: boolean;
  copyVariant?: "primary" | "secondary";
  phone?: boolean;
  scrollable?: boolean;
  className?: string;
};

/** Keeps unsent text selectable with Copy after its input leaves the page. */
export function UnsentWords({
  words,
  title,
  onDismiss,
  copyInHeading,
  copyVariant = "primary",
  phone,
  scrollable,
  className,
}: UnsentWordsProps) {
  const t = useTranslations();
  const textRef = useRef<HTMLParagraphElement>(null);
  const fadeRef = useBlockScrollFade(scrollable);
  const attachText = useCallback(
    (element: HTMLParagraphElement | null) => {
      textRef.current = element;
      fadeRef(element);
    },
    [fadeRef],
  );
  if (!words.trim()) return null;
  return (
    <div
      className={cx(css.root, className)}
      data-unsent-words=""
      data-ends-as-dialog=""
      data-phone={phone || undefined}
    >
      <div className={css.well}>
        {title && (
          <p className={css.title} dir="auto">
            {title}
          </p>
        )}
        <div className={css.wellHeading}>
          <p className={css.label}>{t("ui.patterns.unsentWords.notSent")}</p>
          {copyInHeading && (
            <CopyButton
              text={words}
              selectionRef={textRef}
              variant="ghost"
              size="sm"
            />
          )}
        </div>
        <p
          ref={attachText}
          className={cx(css.text, scrollable && scrollFadeClass)}
          dir="auto"
          data-scrollable={scrollable || undefined}
          tabIndex={scrollable ? 0 : undefined}
        >
          {words}
        </p>
      </div>
      {(!copyInHeading || onDismiss) && (
        <DialogFooter data-sheet={phone || undefined}>
          {onDismiss && (
            <Button onClick={onDismiss}>
              {t("ui.patterns.unsentWords.dismiss")}
            </Button>
          )}
          {!copyInHeading && (
            <CopyButton
              text={words}
              selectionRef={textRef}
              variant={copyVariant}
            />
          )}
        </DialogFooter>
      )}
    </div>
  );
}
