"use client";

import { IconButton } from "@lorebay/ui/icon-button";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "@lorebay/ui/phone-sheet";
import { Ellipsis } from "lucide-react";
import { useRef, type ReactNode } from "react";
import css from "./outline-menu.module.css";

function joinClasses(base?: string, extra?: string) {
  return [base, extra].filter(Boolean).join(" ") || undefined;
}

export function OutlineActionMenu({
  label,
  title,
  context,
  className,
  children,
}: {
  label: string;
  title: ReactNode;
  context?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <PhoneSheet>
      <PhoneSheetTrigger
        ref={trigger}
        render={
          <IconButton
            className={joinClasses(css.trigger, className)}
            size="touch"
            variant="ghost"
            icon={Ellipsis}
            label={label}
            data-outline-menu=""
          />
        }
      />
      <PhoneSheetContent
        title={title}
        context={context}
        initialFocus="content"
        finalFocus={() => trigger.current}
      >
        {children}
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

export function OutlineActionRow({
  action,
  className,
  children,
}: {
  action?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  if (!action) return children;
  return (
    <div className={joinClasses(css.row, className)}>
      <div className={css.main}>{children}</div>
      {action}
    </div>
  );
}

export function OutlineCardMenu({
  menu,
  className,
  children,
}: {
  menu?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  if (!menu) return children;
  return (
    <div className={joinClasses(css.cardWrap, className)}>
      {children}
      <div className={css.cardMenu}>{menu}</div>
    </div>
  );
}
