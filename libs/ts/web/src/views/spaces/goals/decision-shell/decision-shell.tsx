"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogFooter,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { Logo } from "@lorebay/ui/logo";
import { IconButton } from "@lorebay/ui/icon-button";
import { WaitingHint } from "@lorebay/ui/waiting-card";
import { X } from "lucide-react";
import { observeBlockScrollEdges } from "@lorebay/ui/scroll-edges";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import css from "./decision-shell.module.css";

export interface DecisionShellProps {
  title: ReactNode;
  context?: ReactNode;
  contextFirst?: boolean;
  headerActions?: ReactNode;
  phone: boolean;
  /** A 460px question, and on a phone a sheet sized to its content. */
  answer?: boolean;
  onClose: () => void;
  children: ReactNode;
  actions: ReactNode;
  actionHint?: string;
  focused?: boolean;
  initialFocus?: () => HTMLElement | null;
  returnFocus?: HTMLElement | null;
  /** Drives the dialog; the focused page ignores it. */
  open?: boolean;
  onOpenChangeComplete?: (open: boolean) => void;
}

export function DecisionShell({
  title,
  context,
  contextFirst,
  headerActions,
  phone,
  answer,
  onClose,
  children,
  actions,
  actionHint,
  focused,
  initialFocus,
  returnFocus,
  open = true,
  onOpenChangeComplete,
}: DecisionShellProps) {
  const t = useTranslations();
  const [origin] = useState(() =>
    typeof document === "undefined" ? null : document.activeElement,
  );
  const actionBar = (
    <div className={css.actions} data-phone={phone || undefined}>
      {actions}
    </div>
  );
  const byline = context && <div className={css.context}>{context}</div>;
  if (focused)
    return (
      <FocusedPage
        className={css.focused}
        brand={<Logo size="lg" />}
        variant="leading"
        title={<h1>{title}</h1>}
      >
        <div className={css.body}>
          {byline}
          {children}
          {actionBar}
          <WaitingHint>{actionHint}</WaitingHint>
        </div>
      </FocusedPage>
    );
  return (
    <Dialog
      open={open}
      onOpenChangeComplete={onOpenChangeComplete}
      presentation={answer && phone ? "sheet" : "dialog"}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        inert={!open}
        className={css.dialog}
        data-phone={phone || undefined}
        data-answer={answer || undefined}
        initialFocus={initialFocus ?? "content"}
        finalFocus={() => {
          if (returnFocus?.isConnected) return returnFocus;
          if (origin instanceof HTMLElement && origin.isConnected)
            return origin;
          return document.querySelector<HTMLElement>(
            "[data-decision-dock-button]",
          );
        }}
      >
        <header className={css.header}>
          <div
            className={css.headerText}
            data-context-first={contextFirst || undefined}
          >
            {contextFirst && byline}
            <DialogTitle className={css.title}>{title}</DialogTitle>
            {!contextFirst && byline}
          </div>
          {(headerActions || !(answer && phone)) && (
            <div className={css.headerTools}>
              {headerActions}
              {!(answer && phone) && (
                <IconButton
                  className={css.close}
                  icon={X}
                  label={t("web.goals.decisionShell.close")}
                  onClick={onClose}
                />
              )}
            </div>
          )}
        </header>
        <ScrollBody className={css.body}>{children}</ScrollBody>
        <footer className={css.footer}>
          <DialogFooter
            className={css.actions}
            data-phone={phone || undefined}
            data-sheet={phone || undefined}
          >
            {actions}
          </DialogFooter>
          {actionHint && (
            <div className={css.hint}>
              <WaitingHint>{actionHint}</WaitingHint>
            </div>
          )}
        </footer>
      </DialogContent>
    </Dialog>
  );
}

function ScrollBody({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    return observeBlockScrollEdges(element);
  }, []);
  return (
    <div ref={ref} className={className} tabIndex={0}>
      {children}
    </div>
  );
}

export function Cancel({
  onClick,
  phone,
}: {
  onClick: () => void;
  phone: boolean;
}) {
  const t = useTranslations();
  return (
    <Button
      type="button"
      size={phone ? "touch" : "lg"}
      variant="ghost"
      onClick={onClick}
    >
      {t("web.goals.decisionShell.cancel")}
    </Button>
  );
}
