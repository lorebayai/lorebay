"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogFooter,
  DialogContent,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { IconButton } from "@lorebay/ui/icon-button";
import { scrollFadeClass, useBlockScrollFade } from "@lorebay/ui/scroll-area";
import { ArrowLeft, X } from "lucide-react";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { agentPaneWords } from "../../../shell/agent-pane-words";
import styles from "./agent-pane.module.css";

export interface AgentPaneFocusReturn {
  trigger: HTMLElement;
  fallbackId: string;
}

type PaneProps = {
  title: string;
  onClose: () => void;
  children: ReactNode;
  actions?: ReactNode;
  identity?: { face: ReactNode; meta: ReactNode };
  /** A function is asked as the pane closes, for a target known only then. */
  focusReturn?: AgentPaneFocusReturn | (() => HTMLElement | null);
  phone?: boolean;
  /** On a computer, a dialog where the page has no column for the pane. */
  overlay?: boolean;
  variant?: "record" | "request" | "join" | "connect";
  /** A dialog or sheet then has no title of its own: the children render a `DialogTitle`. */
  hideHeader?: boolean;
  /** Drives the dialog; the desktop pane ignores it. */
  open?: boolean;
  onOpenChangeComplete?: (open: boolean) => void;
};

function returnTarget(to: NonNullable<PaneProps["focusReturn"]>) {
  if (typeof to === "function") return to();
  const { trigger, fallbackId } = to;
  if (trigger.isConnected) return trigger;

  const fallback = trigger.ownerDocument.getElementById(fallbackId);
  fallback?.scrollIntoView({ block: "nearest" });
  return fallback;
}

export function AgentPane({ phone, overlay, ...props }: PaneProps) {
  if (phone || overlay)
    return <DialogPane {...props} phone={phone} overlay={overlay} />;
  return <DesktopPane {...props} />;
}

function DialogPane({
  phone,
  overlay,
  title,
  children,
  onClose,
  actions,
  identity,
  variant,
  focusReturn,
  hideHeader = false,
  open = true,
  onOpenChangeComplete,
}: PaneProps) {
  const words = agentPaneWords(useTranslations());
  const full = variant === "record" || variant === "request";
  const presentation = full || !phone ? "dialog" : "sheet";
  return (
    <Dialog
      open={open}
      onOpenChangeComplete={onOpenChangeComplete}
      presentation={presentation}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        inert={!open}
        className={styles.phonePane}
        layout={full ? "full" : "divided"}
        // Over a page a computer focuses the first control; a phone pane stays at its top.
        initialFocus={overlay && !phone ? undefined : "content"}
        finalFocus={focusReturn && (() => returnTarget(focusReturn))}
      >
        {hideHeader ? null : full ? (
          <>
            <div className={styles.phoneHead}>
              <Button
                variant="ghost"
                size="touch"
                leadingIcon={ArrowLeft}
                onClick={onClose}
                data-pane-back=""
              >
                {words.back}
              </Button>
            </div>
          </>
        ) : (
          <header className={styles.head}>
            <DialogTitle className={styles.title}>{title}</DialogTitle>
            {presentation === "sheet" ? (
              <Button variant="ghost" size="touch" onClick={onClose}>
                {words.done}
              </Button>
            ) : (
              <IconButton label={words.close} icon={X} onClick={onClose} />
            )}
          </header>
        )}
        <DialogBody className={styles.phoneBody} scrollFade>
          {identity && (
            <div className={styles.identity}>
              {identity.face}
              <div>
                <DialogTitle className={styles.title}>{title}</DialogTitle>
                <div className={styles.meta}>{identity.meta}</div>
              </div>
            </div>
          )}
          {children}
        </DialogBody>
        {actions && (
          <DialogFooter className={styles.phoneFoot}>{actions}</DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}

function DesktopPane({
  title,
  onClose,
  children,
  actions,
  identity,
  variant,
  focusReturn,
}: PaneProps) {
  const words = agentPaneWords(useTranslations());
  const heading = useRef<HTMLHeadingElement>(null);
  const bodyRef = useBlockScrollFade();
  useLayoutEffect(() => {
    const origin = document.activeElement;
    heading.current?.focus({ preventScroll: true });
    return () => {
      const target = focusReturn ? returnTarget(focusReturn) : origin;
      if (target instanceof HTMLElement && target.isConnected)
        target.focus({ preventScroll: true });
    };
  }, [focusReturn]);

  return (
    <Card
      className={styles.desktopPane}
      data-pane-variant={variant}
      data-connection={variant === "connect" || undefined}
      onKeyDown={(event) => {
        if (
          event.key === "Escape" &&
          !event.nativeEvent.isComposing &&
          !event.defaultPrevented
        ) {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      <header className={styles.head}>
        {identity ? (
          <div className={styles.identity}>
            {identity.face}
            <div>
              <h2 className={styles.title} ref={heading} tabIndex={-1}>
                {title}
              </h2>
              <div className={styles.meta}>{identity.meta}</div>
            </div>
          </div>
        ) : (
          <h2 className={styles.title} ref={heading} tabIndex={-1}>
            {title}
          </h2>
        )}
        <IconButton label={words.close} icon={X} onClick={onClose} />
      </header>
      <div
        ref={bodyRef}
        className={[styles.desktopBody, scrollFadeClass]
          .filter(Boolean)
          .join(" ")}
        data-record={variant === "record" || undefined}
      >
        {children}
      </div>
      {actions && <footer className={styles.desktopFoot}>{actions}</footer>}
    </Card>
  );
}
