"use client";

import { useTranslations } from "#translator";
import { X } from "lucide-react";
import {
  Children,
  Fragment,
  isValidElement,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  type ReactNode,
  type RefObject,
} from "react";
import { Button } from "../../../primitives/button";
import { DrawerClose } from "../../../primitives/drawer";
import { cx } from "../../../styles/cx";
import {
  FormSheet,
  PointerSheet,
  PointerSheetClose,
  PointerSheetTitle,
} from "../../../primitives/dialog/form-sheet";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../../../primitives/dialog";
import { IconButton } from "../../../primitives/icon-button";
import {
  scrollFadeClass,
  useBlockScrollFade,
} from "../../../primitives/scroll-area";
import css from "./space-list.module.css";

export function RecordLayout({
  list,
  children,
  toolbar,
}: {
  list: ReactNode;
  children?: ReactNode;
  toolbar?: ReactNode;
}) {
  return (
    <div className={css.recordLayout} data-open={!!children || undefined}>
      {toolbar && <div className={css.recordToolbar}>{toolbar}</div>}
      <div className={css.recordList}>{list}</div>
      {children}
    </div>
  );
}

export function RecordPane({
  title,
  phone,
  compact,
  onClose,
  returnFocus,
  children,
  actions,
  footer,
  pinned,
  reflowTitle = pinned,
}: {
  title: ReactNode;
  phone: boolean;
  compact?: boolean;
  onClose: () => void;
  returnFocus?: RefObject<HTMLElement | null>;
  children: ReactNode;
  actions?: ReactNode;
  footer?: ReactNode;
  pinned?: boolean;
  reflowTitle?: boolean;
}) {
  const t = useTranslations();
  const titleId = useId();
  const titleRef = useRef<HTMLHeadingElement>(null);
  const paneRef = useRef<HTMLElement>(null);
  const footerRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!phone && returnFocus?.current?.matches(":focus-visible")) {
      titleRef.current?.focus({ preventScroll: true });
    }
  }, [phone, returnFocus, title]);

  useLayoutEffect(() => {
    const pane = paneRef.current;
    const layout = pane?.parentElement;
    if (phone || !pinned || !pane || !layout) return;

    let measuring = true;
    let revealFrame = 0;
    let measureFrame = 0;
    let previousTop: number | undefined;
    const measure = () => {
      if (!measuring) return;
      const top = Math.max(0, pane.getBoundingClientRect().top);
      if (top === previousTop) return;
      previousTop = top;
      pane.style.setProperty("--record-pane-top", `${String(top)}px`);
    };
    const revealFoot = () => {
      if (!measuring) return;
      cancelAnimationFrame(revealFrame);
      revealFrame = requestAnimationFrame(() => {
        measure();
        const bottom = footerRef.current?.getBoundingClientRect().bottom;
        if (bottom === undefined || bottom <= window.innerHeight) return;
        pane.scrollIntoView({ block: "center", behavior: "instant" });
        measure();
      });
    };
    // The top sizes the pane inside the observed layout, so it waits a frame to stay out of the observer's loop.
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(measureFrame);
      measureFrame = requestAnimationFrame(measure);
    });
    observer.observe(layout);
    if (layout.parentElement) observer.observe(layout.parentElement);
    window.addEventListener("resize", revealFoot);
    window.addEventListener("scroll", measure, {
      capture: true,
      passive: true,
    });
    void document.fonts.ready.then(revealFoot);
    measure();
    return () => {
      measuring = false;
      cancelAnimationFrame(revealFrame);
      cancelAnimationFrame(measureFrame);
      observer.disconnect();
      window.removeEventListener("resize", revealFoot);
      window.removeEventListener("scroll", measure, true);
    };
  }, [phone, pinned, title]);

  if (phone) {
    const finalFocus = returnFocus ? () => returnFocus.current : undefined;
    return (
      <PointerSheet
        className={css.recordSheet}
        data-record-compact={compact || undefined}
        data-title-reflow={reflowTitle || undefined}
        finalFocus={finalFocus}
        onClose={onClose}
      >
        <div className={css.paneHeader}>
          <PointerSheetTitle className={css.paneTitle}>
            {title}
          </PointerSheetTitle>
          {actions && <div className={css.paneActions}>{actions}</div>}
          <PointerSheetClose
            className={css.plainClose}
            aria-label={t("ui.spaceParts.recordPane.closeRecord")}
          />
        </div>
        <div
          className={css.paneBody}
          role={compact ? "region" : undefined}
          aria-label={
            compact ? t("ui.spaceParts.recordPane.recordDetails") : undefined
          }
          tabIndex={compact ? 0 : undefined}
        >
          {children}
        </div>
        {footer ? (
          <div className={css.paneFooter}>{footer}</div>
        ) : (
          <div className={css.paneFooter}>
            <DrawerClose render={<Button size="touch" variant="primary" />}>
              {t("ui.spaceParts.recordPane.done")}
            </DrawerClose>
          </div>
        )}
      </PointerSheet>
    );
  }

  return (
    <aside
      className={css.recordPane}
      ref={paneRef}
      data-record-pinned={pinned || undefined}
      data-title-reflow={reflowTitle || undefined}
      aria-labelledby={titleId}
      onKeyDown={(event) => {
        if (
          event.key !== "Escape" ||
          event.nativeEvent.isComposing ||
          event.defaultPrevented
        )
          return;
        if (
          (event.target as HTMLElement).closest(
            '[role="dialog"],[role="menu"],[role="listbox"]',
          )
        )
          return;
        event.stopPropagation();
        onClose();
      }}
    >
      <div className={css.paneHeader}>
        <h2 tabIndex={-1} ref={titleRef} id={titleId} className={css.paneTitle}>
          {title}
        </h2>
        {actions && <div className={css.paneActions}>{actions}</div>}
        <IconButton
          className={css.plainClose}
          icon={X}
          label={t("ui.spaceParts.recordPane.closeRecord")}
          onClick={onClose}
        />
      </div>
      <div
        className={css.paneBody}
        role={pinned ? "region" : undefined}
        aria-label={
          pinned ? t("ui.spaceParts.recordPane.recordDetails") : undefined
        }
        tabIndex={pinned ? 0 : undefined}
      >
        {children}
      </div>
      {footer && (
        <div ref={footerRef} className={css.paneFooter}>
          {footer}
        </div>
      )}
    </aside>
  );
}

export function orderFooterActions(content: ReactNode, phone: boolean) {
  if (!phone) return content;

  const children =
    isValidElement<{ children?: ReactNode }>(content) &&
    content.type === Fragment
      ? content.props.children
      : content;
  const actions = Children.toArray(children);
  const confirm = actions.findIndex(
    (action) =>
      isValidElement<{ variant?: string; "data-decision"?: string }>(action) &&
      (action.props.variant === "primary" ||
        action.props.variant === "danger" ||
        action.props["data-decision"] !== undefined),
  );
  if (confirm < 1) return content;
  const [first] = actions.splice(confirm, 1);
  return [first, ...actions];
}

export function Modal({
  open = true,
  onOpenChangeComplete,
  title,
  description,
  children,
  action,
  onClose,
  phone,
  size,
  scrollBody,
  hideClose,
  question,
}: {
  open?: boolean;
  onOpenChangeComplete?: (open: boolean) => void;
  title: string;
  description?: ReactNode;
  children?: ReactNode;
  action?: ReactNode;
  onClose?: () => void;
  phone: boolean;
  size?: "form";
  scrollBody?: boolean;
  hideClose?: boolean;
  /** A question: a serif title, and no close button on the phone's sheet. */
  question?: boolean;
}) {
  const t = useTranslations();
  const bodyFadeRef = useBlockScrollFade(Boolean(scrollBody && children));
  const body = children && (
    <div
      ref={bodyFadeRef}
      className={cx(css.modalBody, scrollBody && scrollFadeClass)}
      role={scrollBody ? "region" : undefined}
      aria-label={
        scrollBody ? t("ui.spaceParts.recordPane.details") : undefined
      }
      tabIndex={scrollBody ? 0 : undefined}
    >
      {children}
    </div>
  );
  const defaultPhoneFooter =
    phone && !action && onClose ? (
      <DialogFooter data-sheet="">
        {scrollBody ? (
          <DrawerClose render={<Button size="touch" variant="primary" />}>
            {t("ui.spaceParts.recordPane.done")}
          </DrawerClose>
        ) : (
          <DialogClose render={<Button size="touch" variant="primary" />}>
            {t("ui.spaceParts.recordPane.done")}
          </DialogClose>
        )}
      </DialogFooter>
    ) : undefined;
  const footer = action ? (
    <DialogFooter data-sheet={phone || undefined}>
      {orderFooterActions(action, phone)}
    </DialogFooter>
  ) : (
    defaultPhoneFooter
  );
  const modalClassName = cx(css.modal, size === "form" && css.formModal);
  const sheetInset =
    size === "form" ? "var(--confirm-dialog-sheet-padding)" : "var(--space-md)";
  const insets = phone
    ? {
        paddingLeft: `max(${sheetInset}, env(safe-area-inset-left))`,
        paddingRight: `max(${sheetInset}, env(safe-area-inset-right))`,
      }
    : undefined;
  const titleClassName = cx(
    css.dialogTitle,
    question && css.questionTitle,
    hideClose && css.noCloseTitle,
  );
  if (phone && scrollBody)
    return (
      <FormSheet
        open={open}
        onOpenChangeComplete={onOpenChangeComplete}
        title={title}
        description={description}
        onClose={onClose}
        className={modalClassName}
        titleClassName={titleClassName}
        closeClassName={css.plainClose}
        hideClose={hideClose || question}
        style={insets}
      >
        {body}
        {footer}
      </FormSheet>
    );

  return (
    <Dialog
      open={open}
      onOpenChangeComplete={onOpenChangeComplete}
      presentation={phone ? "sheet" : "dialog"}
      dismissible={Boolean(onClose)}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose?.();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        className={modalClassName}
        data-question={question || undefined}
        data-scroll-body={scrollBody || undefined}
        initialFocus="content"
        style={insets}
      >
        <DialogHeader>
          <DialogTitle className={titleClassName}>{title}</DialogTitle>
          {!hideClose && !(question && phone) && (
            <DialogClose
              className={css.plainClose}
              aria-label={t("ui.spaceParts.recordPane.close")}
              disabled={!onClose}
            />
          )}
          {description && <DialogDescription>{description}</DialogDescription>}
        </DialogHeader>
        {body}
        {footer}
      </DialogContent>
    </Dialog>
  );
}

export function Dock({ children }: { children: ReactNode }) {
  return (
    <div className={css.dock} data-space-dock>
      {children}
    </div>
  );
}

export function Cancel({
  onClick,
  disabled,
}: {
  onClick: () => void;
  disabled?: boolean;
}) {
  const t = useTranslations();
  return (
    <Button variant="ghost" disabled={disabled} onClick={onClick}>
      {t("ui.spaceParts.recordPane.cancel")}
    </Button>
  );
}
