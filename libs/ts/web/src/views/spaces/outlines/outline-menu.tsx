"use client";

import { IconButton } from "@lorebay/ui/icon-button";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "@lorebay/ui/phone-sheet";
import { Ellipsis } from "lucide-react";
import { useState, type ReactNode } from "react";
import css from "./outline-menu.module.css";

export function OutlineActionMenu({
  label,
  recordId,
  title,
  context,
  skipFocusReturn,
  children,
}: {
  label: string;
  recordId?: string;
  title: ReactNode;
  context?: ReactNode;
  skipFocusReturn?: () => boolean;
  children:
    ReactNode | ((getOrigin: () => HTMLElement | undefined) => ReactNode);
}) {
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const getOrigin = () => trigger ?? undefined;
  return (
    <PhoneSheet>
      <PhoneSheetTrigger
        ref={setTrigger}
        render={
          <IconButton
            className={css.trigger}
            size="touch"
            variant="ghost"
            icon={Ellipsis}
            label={label}
            data-testid={recordId ? `outline-actions-${recordId}` : undefined}
          />
        }
      />
      <PhoneSheetContent
        title={title}
        context={context}
        initialFocus="content"
        finalFocus={() => (skipFocusReturn?.() ? null : trigger)}
      >
        {typeof children === "function" ? children(getOrigin) : children}
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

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

export function OutlineCardMenu({
  menu,
  children,
}: {
  menu?: ReactNode;
  children: ReactNode;
}) {
  if (!menu) return children;
  return (
    <div className={css.cardWrap}>
      {children}
      <div className={css.cardMenu}>{menu}</div>
    </div>
  );
}
