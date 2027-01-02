"use client";

import { ChevronLeft, Maximize2, X } from "lucide-react";
import {
  createContext,
  Fragment,
  isValidElement,
  useContext,
  useEffect,
  useEffectEvent,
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
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { DialogFooter } from "../../primitives/dialog";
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
  /** The list scrolls with the page, and the panel stays in view beside it. */
  pinned?: boolean;
  phoneBackLabel?: string;
  phoneActions?: ReactNode;
  phoneFooter?: ReactNode;
  recordHeader?: { title: ReactNode; actions?: ReactNode };
};

type OverlayProps = PanelProps & {
  trigger?: ReactElement<Record<string, unknown>>;
  /** Runs once the panel finishes opening or closing. */
  onOpenChangeComplete?: (open: boolean) => void;
  /** Stands in from the screen's edges and leaves the page undimmed; a phone keeps the full screen. */
  floating?: boolean;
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
  stacked?: boolean;
  close?: () => void;
}>({ element: null, phone: false });

/** Closes the push panel around the caller, for content that draws its own Back. */
export function useSidePanelClose() {
  return useContext(PanelActionsContext).close;
}

export type SidePanelActionsProps = {
  /** Submits or continues. Last on desktop, first in a phone's stack. */
  main?: ReactNode;
  /** Leaves or refuses. */
  other?: ReactNode;
  /** Keeps phone actions pinned in the footer, or puts them inline after the step's body. */
  onPhone?: "pinned" | "inline";
  /** Draws the same actions inline when the caller is rendered as a standalone page. */
  inlineWithoutPanel?: boolean;
};

/** Pins a step's actions below an overlay panel's body, or places them inline on a phone. */
export function SidePanelActions({
  main,
  other,
  onPhone = "pinned",
  inlineWithoutPanel,
}: SidePanelActionsProps) {
  const { element, phone, stacked } = useContext(PanelActionsContext);
  const actions = [
    <Fragment key="other">{other}</Fragment>,
    <Fragment key="main">{main}</Fragment>,
  ];
  const ordered = phone || stacked ? actions.reverse() : actions;
  if (phone && onPhone === "inline") {
    return (
      <DialogFooter
        className={styles.inlineActions}
        data-ends-as-dialog=""
        data-sheet
        keepOrder
      >
        {ordered}
      </DialogFooter>
    );
  }
  if (!element) return inlineWithoutPanel ? ordered : null;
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
  expandLabel,
  closeLabel,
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
  const t = useTranslations();
  const resolvedExpandLabel = expandLabel ?? t("ui.patterns.sidePanel.expand");
  const resolvedCloseLabel = closeLabel ?? t("ui.patterns.sidePanel.close");
  const closeButton = (
    <IconButton
      className={styles.close}
      label={resolvedCloseLabel}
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
          {resolvedExpandLabel}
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

/** Whether a side panel fills the screen. Its content picks its phone form with this, not with the page's width. */
export function useSidePanelPhone() {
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

/** An open panel narrows the list and rewraps its rows; scrolls the page so `item` stays put. */
function keepInPlace(root: HTMLElement | null, item: HTMLElement | null) {
  if (!root || !item?.isConnected) return;
  const rect = item.getBoundingClientRect();
  if (window.scrollY === 0 && rect.bottom <= window.innerHeight) return;
  const narrowed = rect.top;
  root.removeAttribute("data-open");
  const before = item.getBoundingClientRect().top;
  root.setAttribute("data-open", "");
  window.scrollBy({
    top: Math.max(-window.scrollY, narrowed - before),
    behavior: "instant",
  });
}

function PushPanel({
  variant = "push",
  pinned = false,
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
  phoneBackLabel,
  phoneActions,
  phoneFooter,
  recordHeader,
}: PushProps) {
  const t = useTranslations();
  const phone = useSidePanelPhone();
  const root = useRef<HTMLDivElement>(null);
  const listRegion = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLElement>(null);
  const previous = useRef({ open, contentKey, phone });
  const lastFocus = useRef<HTMLElement | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  const current = useRef<HTMLElement | null>(null);
  const [actions, setActions] = useState<HTMLDivElement | null>(null);
  const [stacked, setStacked] = useState(false);
  const expand = useRef<HTMLButtonElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const fullScreen = pinned && open && phone;
  const close = () => {
    onOpenChange(false);
  };
  const closeFromPage = useEffectEvent((event: KeyboardEvent) => {
    if (
      !event.defaultPrevented &&
      event.key === "Escape" &&
      !event.isComposing &&
      event.target === document.body
    )
      close();
  });

  // A control that leaves the panel, such as Try again, drops focus on the page, out of the panel's own handler.
  useEffect(() => {
    if (!pinned || !open) return;
    document.addEventListener("keydown", closeFromPage);
    return () => {
      document.removeEventListener("keydown", closeFromPage);
    };
  }, [open, pinned]);

  useLayoutEffect(() => {
    const element = panel.current;
    if (!fullScreen || !element) return;
    element.showPopover();
    return () => {
      if (element.matches(":popover-open")) element.hidePopover();
    };
  }, [fullScreen]);

  useLayoutEffect(() => {
    const before = previous.current;
    previous.current = { open, contentKey, phone };
    if (!open) {
      const { activeElement, body } = document;
      const leavesFocus =
        pinned &&
        activeElement !== body &&
        !panel.current?.contains(activeElement);
      if (before.open && !leavesFocus) {
        focusFirst(
          returnFocus?.current,
          current.current,
          opener.current,
          listRegion.current,
          // A closed pinned list has no box to focus, so its page's own root takes it.
          listRegion.current?.querySelector<HTMLElement>(":scope > [tabindex]"),
        );
      }
      return;
    }
    if (pinned) {
      current.current =
        listRegion.current?.querySelector<HTMLElement>(
          '[aria-current="true"]',
        ) ?? opener.current;
      if (!before.open) keepInPlace(root.current, current.current);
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
  }, [contentKey, open, phone, pinned, returnFocus]);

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
      data-pinned={pinned || undefined}
      data-open={open ? "" : undefined}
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
          // React also bubbles keys here from dialogs and menus drawn outside this element.
          const inside =
            event.target instanceof Node &&
            event.currentTarget.contains(event.target);
          if (
            !open ||
            !inside ||
            event.key !== "Escape" ||
            event.nativeEvent.isComposing ||
            event.defaultPrevented
          )
            return;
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
          data-ends-as-dialog=""
          aria-label={label}
          inert={!open}
          // Some Safari versions place a fixed box against a query container; the top layer always fills the screen.
          popover={fullScreen ? "manual" : undefined}
          data-side-panel-screen={fullScreen || undefined}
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
                {phoneBackLabel ?? t("ui.patterns.sidePanel.back")}
              </Button>
              {phoneActions}
            </div>
            <PanelActionsContext.Provider
              value={{ element: actions, phone, stacked, close }}
            >
              {/* A pinned panel's route draws its new record at once, so a fade would hide it. */}
              <PanelBody
                open={open}
                contentKey={pinned ? undefined : contentKey}
              >
                {children}
              </PanelBody>
            </PanelActionsContext.Provider>
            <DialogFooter
              ref={footer == null ? setActions : undefined}
              className={cx(styles.footer, footer == null && styles.actions)}
              data-sheet={phone || undefined}
              onStackedChange={setStacked}
            >
              {footer}
            </DialogFooter>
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
  const phone = useSidePanelPhone();
  const [actions, setActions] = useState<HTMLDivElement | null>(null);
  const [stacked, setStacked] = useState(false);
  const expand = useRef<HTMLButtonElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const scrollTitle = useOverflowProps("inline");
  const record = displayed.variant === "record";
  const floating = (displayed.floating && !phone) || undefined;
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
      <DrawerBackdrop className={styles.backdrop} data-floating={floating} />
      <DrawerContent
        aria-label={label}
        className={cx(styles.overlay, className)}
        inert={!open}
        initialFocus={() =>
          title.current ?? expand.current ?? closeButton.current
        }
        data-variant="overlay"
        data-record={variant === "record" || undefined}
        data-floating={floating}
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
          <PanelActionsContext.Provider
            value={{ element: actions, phone, stacked }}
          >
            {children}
          </PanelActionsContext.Provider>
        </PanelBody>
        <DialogFooter
          ref={footer == null ? setActions : undefined}
          className={cx(styles.footer, footer == null && styles.actions)}
          data-sheet={phone || undefined}
          onStackedChange={setStacked}
        >
          {footer}
        </DialogFooter>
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
