"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { useEffectEvent, useId, useLayoutEffect, useRef } from "react";
import type { InboxWriteRetry } from "./inbox-model";
import css from "./inbox-view.module.css";

export function FailedWrites({
  retries = [],
  nameOf,
  phoneRecord,
  returnFocus,
}: {
  retries?: readonly InboxWriteRetry[];
  /** Names a write's record; leave it out inside that record. */
  nameOf?: (id: string) => string | undefined;
  phoneRecord?: boolean;
  /** Takes the focus the last answered row held. */
  returnFocus: () => void;
}) {
  const t = useTranslations();
  const rowId = useId();
  const rows = useRef<HTMLUListElement>(null);
  const pressed = useRef<{ key: string; index: number }>(undefined);
  const restoreFocus = useEffectEvent((index: number) => {
    if (document.activeElement !== document.body) return;
    const buttons = rows.current?.querySelectorAll("button");
    const next = buttons?.[Math.min(index, buttons.length - 1)];
    if (next) next.focus();
    else returnFocus();
  });

  useLayoutEffect(() => {
    const row = pressed.current;
    if (
      !row ||
      retries.some(
        ({ key, disabled, sending }) => key === row.key || disabled || sending,
      )
    )
      return;
    pressed.current = undefined;
    restoreFocus(row.index);
  }, [retries]);

  useLayoutEffect(
    () => () => {
      const row = pressed.current;
      if (!row) return;
      pressed.current = undefined;
      // The focused button is still in the DOM during layout cleanup.
      requestAnimationFrame(() => {
        restoreFocus(row.index);
      });
    },
    [],
  );

  const [first, second] = retries;
  if (!first) return null;
  return (
    <Notice
      tone="danger"
      variant="boxed"
      role="alert"
      className={css.failedWrites}
    >
      {second &&
        t("web.catchUp.inbox.failedWritesMultiple", {
          brand: t("brand"),
          count: retries.length,
        })}
      <ul
        ref={rows}
        className={css.failedRows}
        data-phone-record={phoneRecord || undefined}
        role="list"
      >
        {retries.map(
          ({ id, key, action, detail, disabled, sending, run }, index) => {
            const name = nameOf?.(id);
            const description = `${rowId}-${String(index)}`;
            return (
              <li key={key} className={css.failedRow}>
                <span id={description}>
                  {!second && <span>{detail}</span>}
                  {name && (
                    <span className={css.failedName} dir="auto">
                      {name}
                    </span>
                  )}
                  {(second || nameOf) && (
                    <span className={css.failedAction}>{action}</span>
                  )}
                </span>
                <Button
                  size="sm"
                  aria-describedby={description}
                  loading={sending}
                  disabled={disabled && !sending}
                  onClick={() => {
                    pressed.current = { key, index };
                    run();
                  }}
                >
                  {t("web.catchUp.inbox.tryAgain")}
                </Button>
              </li>
            );
          },
        )}
      </ul>
    </Notice>
  );
}
