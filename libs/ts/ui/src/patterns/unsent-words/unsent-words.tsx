"use client";

import { useTranslations } from "#translator";
import { useRef, type RefObject } from "react";
import { Button } from "../../primitives/button";
import { CopyButton } from "../../primitives/copy-button";
import { DialogFooter } from "../../primitives/dialog";
import { cx } from "../../styles/cx";
import css from "./unsent-words.module.css";

export type UnsentWordsProps = {
  /** Typed words that were never sent from this page; blank or whitespace renders nothing. */
  words: string;
  /** Optional question label when more than one unsent answer is shown. */
  title?: string;
  /** Optional dismiss handler shown beside Copy. */
  onDismiss?: () => void;
  hideActions?: boolean;
  textRef?: RefObject<HTMLParagraphElement | null>;
  phone?: boolean;
  className?: string;
};

/** Keeps unsent text selectable with Copy after its input leaves the page. */
export function UnsentWords({
  words,
  title,
  onDismiss,
  hideActions,
  textRef,
  phone,
  className,
}: UnsentWordsProps) {
  const t = useTranslations();
  const ownTextRef = useRef<HTMLParagraphElement>(null);
  const selectionRef = textRef ?? ownTextRef;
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
        <p className={css.label}>{t("ui.patterns.unsentWords.notSent")}</p>
        <p ref={selectionRef} className={css.text} dir="auto">
          {words}
        </p>
      </div>
      {!hideActions && (
        <DialogFooter data-sheet={phone || undefined}>
          {onDismiss && (
            <Button onClick={onDismiss}>
              {t("ui.patterns.unsentWords.dismiss")}
            </Button>
          )}
          <CopyButton
            text={words}
            selectionRef={selectionRef}
            variant="primary"
          />
        </DialogFooter>
      )}
    </div>
  );
}
