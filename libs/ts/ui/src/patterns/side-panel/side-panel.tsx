"use client";

import { ChevronLeft, Maximize2, X } from "lucide-react";
import {
  createContext,
  Fragment,
  isValidElement,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactElement,
  type Key,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import {
  Drawer,
  DrawerBackdrop,
  DrawerClose,
  DrawerContent,
  DrawerDescription,
  DrawerTrigger,
} from "../../primitives/drawer";
import { IconButton } from "../../primitives/icon-button";
import { cx } from "../../styles/cx";
import { InlineOverflow } from "../../styles/inline-overflow";
import { useOverflowProps } from "../../styles/overflow";
import { observeBlockScrollEdges } from "../../styles/scroll-edges";
import styles from "./side-panel.module.css";

type PanelProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  label: string;
  children: ReactNode;
  contentKey?: Key;
  onExpand?: () => void;
  expandLabel?: string;
  closeLabel?: string;
  /** Pinned below the scrolling body, for the panel's actions. */
  footer?: ReactNode;
  className?: string;
  returnFocus?: RefObject<HTMLElement | null>;
};

type PushProps = PanelProps & {
  variant?: "push" | "record";
  list: ReactNode;
  phoneBackLabel?: string;
  phoneActions?: ReactNode;
  phoneFooter?: ReactNode;
  recordHeader?: { title: ReactNode; actions?: ReactNode };
};

type OverlayProps = PanelProps & {
  trigger?: ReactElement<Record<string, unknown>>;
  /** Runs once the panel finishes opening or closing. */
  onOpenChangeComplete?: (open: boolean) => void;
} & (
    | { variant: "overlay" }
    | {
        variant: "record";
        description?: ReactNode;
        phoneActions?: ReactNode;
        recordHeader?: { title: ReactNode; actions?: ReactNode };
      }
  );

export type SidePanelProps = PushProps | OverlayProps;

const PanelActionsContext = createContext<{
  element: HTMLElement | null;
  phone: boolean;
}>({ element: null, phone: false });

export type SidePanelActionsProps = {
  /** Submits or continues. Last on desktop, first in a phone's stack. */
  main?: ReactNode;
  /** Leaves or refuses. */
  other?: ReactNode;
  /** Keeps phone actions pinned in the footer, or puts them inline after the step's body. */
  onPhone?: "pinned" | "inline";
};

/** Pins a step's actions below an overlay panel's body, or places them inline on a phone. */
export function SidePanelActions({
  main,
  other,
  onPhone = "pinned",
}: SidePanelActionsProps) {
  const { element, phone } = useContext(PanelActionsContext);
  const actions = [
    <Fragment key="other">{other}</Fragment>,
    <Fragment key="main">{main}</Fragment>,
  ];
  const ordered = phone ? actions.reverse() : actions;
  if (phone && onPhone === "inline") {
    return <div className={styles.inlineActions}>{ordered}</div>;
  }
  if (!element) return null;
  return createPortal(ordered, element);
}

function PanelToolbar({
  title,
  description,
  actions,
  onExpand,
  onClose,
  expandRef,
  closeRef,
  expandLabel = "Expand",
  closeLabel = "Close the panel",
}: {
  title?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  onExpand?: () => void;
  onClose?: () => void;
  expandRef?: RefObject<HTMLButtonElement | null>;
  closeRef?: RefObject<HTMLButtonElement | null>;
  expandLabel?: string;
  closeLabel?: string;
}) {
  const closeButton = (
    <IconButton
      className={styles.close}
      label={closeLabel}
      icon={X}
      onClick={onClose}
      ref={closeRef}
    />
  );
  return (
    <div className={styles.toolbar}>
      {title}
      {actions != null && (
        <div className={styles.toolbarActions}>{actions}</div>
      )}
      {onExpand && (
        <Button
          className={styles.expand}
          size="sm"
          variant="ghost"
          leadingIcon={Maximize2}
          onClick={onExpand}
          ref={expandRef}
        >
          {expandLabel}
        </Button>
      )}
      {onClose ? (
        closeButton
      ) : (
        <DrawerClose render={closeButton}>
          <Icon icon={X} />
        </DrawerClose>
      )}
      {description}
    </div>
  );
}

function PanelBody({
  contentKey,
  children,
  open,
  retainDuringExit,
}: Pick<PanelProps, "contentKey" | "children" | "open"> & {
  retainDuringExit?: boolean;
}) {
  const scroll = useRef<HTMLDivElement>(null);
  const scrolling = useOverflowProps("both");
  const body = useRef<HTMLDivElement>(null);
  const [displayedKey, setDisplayedKey] = useState(contentKey);
  const [displayedChildren, setDisplayedChildren] = useState(children);
  const [target, setTarget] = useState({ contentKey, open, instant: false });
  const swapping = displayedKey !== contentKey;
  const childKey = isValidElement(children) ? children.key : null;
  const displayedChildKey = isValidElement(displayedChildren)
    ? displayedChildren.key
    : null;
  if (target.contentKey !== contentKey || target.open !== open) {
    // The transition key can stay put for a keyboard swap between distinct React records.
    const replacesBody = childKey != null && displayedChildKey != null;
    const retargetsSwap =
      target.open && open && target.contentKey !== displayedKey && replacesBody;
    if (retargetsSwap && childKey === displayedChildKey)
      setDisplayedKey(contentKey);
    setTarget({
      contentKey,
      open,
      instant: retargetsSwap && !swapping && childKey !== displayedChildKey,
    });
  }
  if (!swapping && displayedChildren !== children) {
    setDisplayedChildren(children);
  }

  useLayoutEffect(() => {
    const element = scroll.current;
    if (!element) return;
    return observeBlockScrollEdges(element);
  }, []);

  useLayoutEffect(() => {
    if (open && scroll.current) scroll.current.scrollTop = 0;
  }, [open, displayedChildKey]);

  useLayoutEffect(() => {
    if (!swapping || (retainDuringExit && !open)) return;
    const update = () => {
      setDisplayedKey(contentKey);
      if (scroll.current) scroll.current.scrollTop = 0;
    };
    const duration = body.current
      ? Number.parseFloat(getComputedStyle(body.current).transitionDuration) *
        1000
      : 0;
    if (!duration) {
      update();
      return;
    }
    const timer = window.setTimeout(update, duration);
    return () => {
      window.clearTimeout(timer);
    };
  }, [contentKey, open, retainDuringExit, swapping]);

  return (
    <div
      className={styles.scroll}
      data-overflowing={scrolling["data-overflowing"]}
      ref={(element) => {
        scroll.current = element;
        scrolling.ref(element);
      }}
      tabIndex={scrolling.tabIndex}
    >
      <div
        className={styles.body}
        ref={body}
        data-swapping={swapping ? "" : undefined}
        data-swap-instant={target.instant ? "" : undefined}
        inert={swapping}
      >
        {swapping ? displayedChildren : children}
      </div>
    </div>
  );
}

const phoneLayout =
  "(width < 640px), (height <= 430px) and (orientation: landscape) and (pointer: coarse)";

function subscribeToPhoneLayout(onChange: () => void) {
  const media = window.matchMedia(phoneLayout);
  media.addEventListener("change", onChange);
  return () => {
    media.removeEventListener("change", onChange);
  };
}

function usePhoneLayout() {
  return useSyncExternalStore(
    subscribeToPhoneLayout,
    () => window.matchMedia(phoneLayout).matches,
    () => false,
  );
}

function canReceiveFocus(
  element: HTMLElement | null | undefined,
): element is HTMLElement {
  return Boolean(
    element?.isConnected &&
    element.getClientRects().length &&
    !element.closest(
      "[hidden], [aria-hidden=true], [inert], :disabled, [aria-disabled=true]",
    ) &&
    getComputedStyle(element).visibility === "visible",
  );
}

function focusFirst(...targets: (HTMLElement | null | undefined)[]) {
  for (const target of targets) {
    if (!canReceiveFocus(target)) continue;
    target.focus({ preventScroll: true });
    if (target.ownerDocument.activeElement === target) return;
  }
}

function PushPanel({
  variant = "push",
  open,
  onOpenChange,
  label,
  children,
  contentKey,
  onExpand,
  expandLabel,
  closeLabel,
  footer,
  className,
  returnFocus,
  list,
  phoneBackLabel = "Back",
  phoneActions,
  phoneFooter,
  recordHeader,
}: PushProps) {
  const phone = usePhoneLayout();
  const root = useRef<HTMLDivElement>(null);
  const listRegion = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLElement>(null);
  const previous = useRef({ open, contentKey, phone });
  const lastFocus = useRef<HTMLElement | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  const expand = useRef<HTMLButtonElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const close = () => {
    onOpenChange(false);
  };

  useLayoutEffect(() => {
    const before = previous.current;
    previous.current = { open, contentKey, phone };
    if (!open) {
      if (before.open) {
        focusFirst(returnFocus?.current, opener.current, listRegion.current);
      }
      return;
    }

    // Browsers can blur a control as soon as a responsive style hides it.
    const active = document.activeElement;
    const lostFocus =
      before.phone !== phone &&
      lastFocus.current != null &&
      (active === lastFocus.current || active === document.body) &&
      !canReceiveFocus(lastFocus.current);

    if (
      !before.open ||
      (!phone && before.contentKey !== contentKey) ||
      lostFocus
    ) {
      if (phone) focusFirst(back.current, panel.current);
      else focusFirst(expand.current, closeButton.current, panel.current);
    }
  }, [contentKey, open, phone, returnFocus]);

  useLayoutEffect(() => {
    const host = root.current;
    const listElement = listRegion.current;
    if (!open || !host || !listElement) return;

    const resize = new ResizeObserver(() => {
      const focused = lastFocus.current;
      if (
        focused == null ||
        !listElement.contains(focused) ||
        getComputedStyle(listElement).visibility !== "hidden" ||
        getComputedStyle(focused).visibility === "visible"
      ) {
        return;
      }

      const { activeElement, body } = host.ownerDocument;
      if (activeElement === focused || activeElement === body) {
        focusFirst(expand.current, closeButton.current, panel.current);
      }
    });
    resize.observe(host);
    return () => {
      resize.disconnect();
    };
  }, [open]);

  return (
    <div
      ref={root}
      className={cx(styles.root, className)}
      data-variant={variant}
      data-record-header={Boolean(recordHeader) || undefined}
    >
      <div
        className={styles.split}
        data-open={open ? "" : undefined}
        onFocusCapture={(event) => {
          if (event.target instanceof HTMLElement)
            lastFocus.current = event.target;
        }}
        onBlurCapture={(event) => {
          const next =
            event.relatedTarget === event.currentTarget.ownerDocument.body
              ? null
              : event.relatedTarget;
          const focused = event.target;
          if (
            (next && !event.currentTarget.contains(next)) ||
            (!next &&
              focused instanceof HTMLElement &&
              listRegion.current?.contains(focused) &&
              canReceiveFocus(focused))
          ) {
            lastFocus.current = null;
          }
        }}
        onKeyDown={(event) => {
          if (!open || event.key !== "Escape" || event.defaultPrevented) return;
          event.stopPropagation();
          close();
        }}
      >
        <div
          className={styles.list}
          inert={open && phone}
          ref={listRegion}
          tabIndex={-1}
          onFocusCapture={(event) => {
            if (event.target instanceof HTMLElement)
              opener.current = event.target;
          }}
        >
          {list}
        </div>
        <aside
          className={styles.pushPanel}
          aria-label={label}
          inert={!open}
          ref={panel}
          tabIndex={-1}
        >
          <div className={styles.pin}>
            <PanelToolbar
              title={
                recordHeader && (
                  <InlineOverflow as="h2" className={styles.recordTitle}>
                    {recordHeader.title}
                  </InlineOverflow>
                )
              }
              actions={recordHeader?.actions}
              onExpand={onExpand}
              onClose={close}
              expandRef={expand}
              closeRef={closeButton}
              expandLabel={expandLabel}
              closeLabel={closeLabel}
            />
            <div className={styles.phoneToolbar}>
              <Button
                className={styles.phoneBack}
                variant="ghost"
                ref={back}
                leadingIcon={ChevronLeft}
                onClick={close}
              >
                {phoneBackLabel}
              </Button>
              {phoneActions}
            </div>
            <PanelBody open={open} contentKey={contentKey}>
              {children}
            </PanelBody>
            {footer != null && <div className={styles.footer}>{footer}</div>}
            {phoneFooter != null && (
              <div className={styles.phoneFooter}>{phoneFooter}</div>
            )}
          </div>
        </aside>
      </div>
    </div>
  );
}

function OverlayPanel(props: OverlayProps) {
  const [shown, setShown] = useState<OverlayProps>();
  if (props.open && shown !== props) setShown(props);
  const displayed = props.open ? props : (shown ?? props);
  const { open, onOpenChange, onOpenChangeComplete, returnFocus, trigger } =
    props;
  const {
    label,
    children,
    contentKey,
    onExpand,
    expandLabel,
    closeLabel,
    footer,
    variant,
    className,
  } = displayed;
  const phone = usePhoneLayout();
  const [actions, setActions] = useState<HTMLDivElement | null>(null);
  const expand = useRef<HTMLButtonElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const scrollTitle = useOverflowProps("inline");
  const record = displayed.variant === "record";
  const heading = record && (
    <h2
      className={styles.recordTitle}
      ref={(element) => {
        title.current = element;
        scrollTitle.ref(element);
      }}
      tabIndex={scrollTitle.tabIndex ?? -1}
    >
      {displayed.recordHeader?.title ?? label}
    </h2>
  );
  const description = record && displayed.description != null && (
    <DrawerDescription className={styles.recordDescription}>
      {displayed.description}
    </DrawerDescription>
  );

  // The modal guard can swallow desktop clicks even after the backdrop becomes inert.
  return (
    <Drawer
      side="end"
      open={open}
      modal={open || phone}
      onOpenChange={onOpenChange}
      onOpenChangeComplete={(nextOpen) => {
        if (!nextOpen && !open) setShown(undefined);
        onOpenChangeComplete?.(nextOpen);
      }}
    >
      {trigger != null && <DrawerTrigger render={trigger} />}
      <DrawerBackdrop className={styles.backdrop} />
      <DrawerContent
        aria-label={label}
        className={cx(styles.overlay, className)}
        inert={!open}
        initialFocus={() =>
          title.current ?? expand.current ?? closeButton.current
        }
        data-variant="overlay"
        data-record={variant === "record" || undefined}
        data-phone={phone || undefined}
        finalFocus={returnFocus ? () => returnFocus.current : undefined}
      >
        <PanelToolbar
          title={(phone || (record && displayed.recordHeader)) && heading}
          description={phone && description}
          actions={
            record
              ? (displayed.recordHeader?.actions ??
                (phone && displayed.phoneActions))
              : undefined
          }
          onExpand={onExpand}
          expandRef={expand}
          closeRef={closeButton}
          expandLabel={expandLabel}
          closeLabel={closeLabel}
        />
        <PanelBody open={open} contentKey={contentKey} retainDuringExit>
          {!phone && (!record || !displayed.recordHeader) && heading}
          {!phone && description}
          <PanelActionsContext.Provider value={{ element: actions, phone }}>
            {children}
          </PanelActionsContext.Provider>
        </PanelBody>
        {footer != null ? (
          <div className={styles.footer}>{footer}</div>
        ) : (
          <div ref={setActions} className={cx(styles.footer, styles.actions)} />
        )}
      </DrawerContent>
    </Drawer>
  );
}

export function SidePanel(props: SidePanelProps) {
  return "list" in props ? (
    <PushPanel {...props} />
  ) : (
    <OverlayPanel {...props} />
  );
}
