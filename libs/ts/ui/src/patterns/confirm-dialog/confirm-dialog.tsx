"use client";

import {
  DrawerClose,
  DrawerDescription,
  DrawerTitle,
  DrawerTrigger,
} from "@ui-sdk/react/drawer";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { ChevronRight } from "lucide-react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  AlertDialogTrigger,
  type AlertDialogProps,
} from "../../primitives/alert-dialog";
import { Button } from "../../primitives/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  type DialogCloseProps,
  type DialogContentProps,
  type DialogProps,
} from "../../primitives/dialog";
import { PointerSheetSurface } from "../../primitives/dialog/form-sheet";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "../../primitives/disclosure";
import { Drawer } from "../../primitives/drawer";
import { Field, FieldLabel } from "../../primitives/field";
import { Input } from "../../primitives/input";
import { Notice } from "../../primitives/notice";
import { usePhonePreference } from "../../primitives/popover/use-opens-as-sheet";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { InlineOverflow } from "../../styles/inline-overflow";
import { observeBlockScrollEdges } from "../../styles/scroll-edges";
import { useOverflowProps } from "../../styles/overflow";
import styles from "./confirm-dialog.module.css";

export type ConfirmDialogRow =
  | readonly [label: string, value: ReactNode, id?: string]
  | readonly [label: ReactElement, value: ReactNode, id: string];

export interface ConfirmDialogSection {
  id?: string;
  heading: string;
  content?: ReactNode;
  contentStyle?: "plain";
  rows?: readonly ConfirmDialogRow[];
}

interface TypedConfirmation {
  confirmationText: string;
  exactConfirmation?: boolean;
  normalizeValue?: (value: string) => string | null;
  onValueChange?: (value: string) => void;
  confirmationLabel: ReactNode;
  mismatchMessage: ReactNode;
  blockedLabel: ReactNode;
  inputMode?: "email";
  required?: boolean;
  confirmationDescription?: ReactNode;
  confirmOnEnter?: boolean;
}

type ConfirmationCase =
  | { variant?: "with-consequences" }
  | {
      variant: "counted-effects";
      sections: readonly ConfirmDialogSection[];
      confirmation?: TypedConfirmation;
    }
  | ({ variant: "type-to-confirm" } & TypedConfirmation)
  | {
      variant: "required-reason";
      reason: ReactNode;
      reasonFilled: boolean;
      blockedLabel: ReactNode;
    };

type ConfirmDialogBodyProps = ConfirmationCase & {
  title: ReactNode;
  description?: ReactNode;
  face?: ReactNode;
  focusTitleOnChange?: boolean;
  width?: "question" | "reading";
  facts?: readonly ConfirmDialogRow[];
  details?: readonly ConfirmDialogSection[];
  /** Repeats critical summary facts when it replaces them on desktop or opens the phone details view. */
  changes?: ReactNode;
  consequences?: ReactNode;
  secondaryAction?: ReactNode;
  /** A place link or a link-rendered button beside the two answers. */
  thirdAnswer?: ReactNode;
  /** Pinned directly above the footer buttons so warnings and refusals stay in sight while details scroll. */
  notice?: ReactNode;
  /** Keeps the note in view on desktop and scrolls it with the impacts on phone sheets. */
  effectsNote?: ReactNode;
  children?: ReactNode;
  confirmLabel?: ReactNode;
  primaryAction?: ReactNode;
  confirmDisabled?: boolean;
  /** Set only while the call is in flight. Passing it, even as false, keeps a disabled confirm button focusable. */
  confirmLoading?: boolean;
  /** Kept beside the spinner while the call is in flight. */
  confirmLoadingLabel?: string;
  cancelLabel: ReactNode;
  tone?: "default" | "danger";
  layout?: "sectioned" | "membership-departure" | "impact";
  /** Moves the cancel button into the header of a membership-departure sheet. */
  closeInHeader?: boolean;
  /** Keeps the sheet open on outside press while children hold typed text. */
  keepOnOutsidePress?: boolean;
  onConfirm?: DialogCloseProps["action"];
};

export type ConfirmDialogProps = Omit<AlertDialogProps, "children"> & {
  presentation?: DialogProps["presentation"] | "full";
  role?: "alertdialog" | "dialog";
} & Pick<DialogContentProps, "finalFocus"> &
  ConfirmDialogBodyProps & {
    className?: string;
    trigger?: ReactElement;
  };

type OpenChange = NonNullable<DialogProps["onOpenChange"]>;

export function ConfirmDialog(props: ConfirmDialogProps) {
  const {
    className,
    trigger,
    presentation,
    role = "alertdialog",
    finalFocus,
    onOpenChange,
    open,
    defaultOpen,
    controller,
    dismissible,
    onDismissAttempt,
    onOpenChangeComplete,
    onPayloadChange,
    pendingAnnouncement,
    persistentElements,
    container,
    debug,
  } = props;
  const phone = usePhonePreference();
  const automatic = !presentation || presentation === "auto";
  const wantsSheet = presentation === "sheet" || (automatic && phone === true);
  const [localOpen, setLocalOpen] = useState(defaultOpen ?? false);
  const visible = open ?? localOpen;
  const [openAsSheet, setOpenAsSheet] = useState<boolean>();
  const [viewingDetails, setViewingDetails] = useState(false);
  const hasInternalDraftRef = useRef(false);
  const onDraftChange = useCallback((hasDraft: boolean) => {
    hasInternalDraftRef.current = hasDraft;
  }, []);
  if (!controller && !visible && viewingDetails) {
    setViewingDetails(false);
  }
  if (
    !controller &&
    visible &&
    automatic &&
    openAsSheet === undefined &&
    phone !== undefined
  ) {
    setOpenAsSheet(wantsSheet);
  }
  const sheet = automatic ? (openAsSheet ?? wantsSheet) : wantsSheet;
  const focusReplacement = useRef(false);
  const bindTrigger = useCallback((button: HTMLButtonElement | null) => {
    if (button && focusReplacement.current) {
      focusReplacement.current = false;
      button.focus({ preventScroll: true });
    }
  }, []);
  const useOwnedTriggerFocus =
    !!trigger && (finalFocus === undefined || finalFocus === "trigger");
  const surface = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const dialog = surface.current;
    if (
      !dialog ||
      !container ||
      !("getBoundingClientRect" in container) ||
      presentation !== "dialog" ||
      open === false
    )
      return;
    const target = container;
    const viewport = target.ownerDocument.defaultView;
    if (!viewport) return;

    const position = () => {
      const bounds = target.getBoundingClientRect();
      const { clientWidth, clientHeight } =
        target.ownerDocument.documentElement;
      const visibleLeft = Math.max(0, bounds.left);
      const visibleRight = Math.min(clientWidth, bounds.right);
      const visibleTop = Math.max(0, bounds.top);
      const visibleBottom = Math.min(clientHeight, bounds.bottom);
      const availableWidth = visibleRight - visibleLeft;
      const availableHeight = visibleBottom - visibleTop;
      if (availableWidth <= 0 || availableHeight <= 0) return;
      dialog.style.maxInlineSize = `min(calc(100% - 2 * var(--space-gutter-phone)), max(0px, calc(${String(availableWidth)}px - 2 * var(--space-sm))))`;
      dialog.style.maxBlockSize = `min(calc(min(100dvh, var(--visual-viewport-height, 100dvh)) - 2 * var(--space-gutter-phone)), max(0px, calc(${String(availableHeight)}px - 2 * var(--space-sm))))`;
      const { offsetWidth, offsetHeight } = dialog;
      const x = Math.min(
        clientWidth - offsetWidth / 2,
        Math.max(offsetWidth / 2, (visibleLeft + visibleRight) / 2),
      );
      const y = Math.min(
        clientHeight - offsetHeight / 2,
        Math.max(offsetHeight / 2, (visibleTop + visibleBottom) / 2),
      );
      dialog.style.translate = `${String(x - clientWidth / 2)}px ${String(y - clientHeight / 2)}px`;
    };

    position();
    const resize = new ResizeObserver(position);
    resize.observe(target);
    resize.observe(dialog);
    viewport.addEventListener("resize", position);
    viewport.addEventListener("scroll", position, true);
    return () => {
      resize.disconnect();
      viewport.removeEventListener("resize", position);
      viewport.removeEventListener("scroll", position, true);
      dialog.style.removeProperty("max-inline-size");
      dialog.style.removeProperty("max-block-size");
      dialog.style.removeProperty("translate");
    };
  }, [container, open, presentation]);
  const forwardOpenChange: OpenChange = (nextOpen, details) => {
    if (
      !nextOpen &&
      sheet &&
      viewingDetails &&
      details.reason === "escape-key"
    ) {
      details.cancel();
      if (props.confirmLoading !== true) setViewingDetails(false);
      return;
    }
    if (
      !nextOpen &&
      details.reason !== "action" &&
      (props.confirmLoading === true || dismissible === false)
    ) {
      details.cancel();
      return;
    }
    if (details.reason === "outside-press") {
      const holdsDraft =
        Boolean(props.keepOnOutsidePress) ||
        (props.layout !== "impact" && hasInternalDraftRef.current) ||
        (props.variant === "required-reason" && props.reasonFilled);
      if (holdsDraft) {
        details.cancel();
        return;
      }
      onOpenChange?.(nextOpen, {
        reason: "close-press",
        source: details.source,
        cancel: details.cancel,
        get canceled() {
          return details.canceled;
        },
      });
      if (!details.canceled && open === undefined) setLocalOpen(nextOpen);
      return;
    }
    if (details.reason === "swipe") {
      // A sheet swipe is a cancellation in the AlertDialog callback contract.
      onOpenChange?.(nextOpen, {
        reason: "close-press",
        source: details.source,
        cancel: details.cancel,
        get canceled() {
          return details.canceled;
        },
      });
    } else {
      onOpenChange?.(nextOpen, details);
    }
    if (!details.canceled && open === undefined) setLocalOpen(nextOpen);
  };

  function completeOpenChange(nextOpen: boolean) {
    if (!nextOpen) {
      focusReplacement.current = useOwnedTriggerFocus && sheet !== wantsSheet;
      setOpenAsSheet(undefined);
      setViewingDetails(false);
      hasInternalDraftRef.current = false;
    }
    onOpenChangeComplete?.(nextOpen);
  }
  const initialFocus =
    props.variant === "type-to-confirm"
      ? "[data-confirm-input]"
      : "[data-confirm-field], [data-confirm-cancel]";

  const rootProps = {
    debug,
    container,
    dismissible,
    onDismissAttempt,
    onPayloadChange,
    pendingAnnouncement,
    persistentElements,
  };
  const triggerRender = trigger as
    ReactElement<Record<string, unknown>> | undefined;
  const full = presentation === "full";
  const contentProps = {
    ref: surface,
    className: cx(styles.content, className),
    "data-variant": props.variant ?? "with-consequences",
    "data-layout": props.layout,
    "data-changes": props.changes != null || undefined,
    "data-changes-open": (props.changes != null && viewingDetails) || undefined,
    "data-width": props.width === "reading" ? "reading" : undefined,
    "data-full": full ? "" : undefined,
    "data-typed":
      props.variant === "counted-effects" && !!props.confirmation
        ? ""
        : undefined,
    initialFocus,
    finalFocus,
  };
  // AlertDialog controllers expose a result type that excludes sheet dismissals.
  if (controller) {
    return (
      <AlertDialog
        {...rootProps}
        open={open}
        defaultOpen={defaultOpen}
        controller={controller}
        onOpenChange={onOpenChange}
        onOpenChangeComplete={completeOpenChange}
      >
        {triggerRender && <AlertDialogTrigger render={triggerRender} />}
        <AlertDialogBackdrop />
        <AlertDialogContent {...contentProps} data-presentation="dialog">
          <ConfirmDialogBody
            {...props}
            alertController
            viewingDetails={viewingDetails}
            onViewingDetailsChange={setViewingDetails}
            stackedActions={full || phone === true}
          />
        </AlertDialogContent>
      </AlertDialog>
    );
  }

  if (sheet) {
    return (
      <Drawer
        {...rootProps}
        open={visible}
        side="bottom"
        driver="pointer"
        modal
        closeOnOutsidePress
        onOpenChange={forwardOpenChange}
        onOpenChangeComplete={completeOpenChange}
      >
        {triggerRender && (
          <DrawerTrigger ref={bindTrigger} render={triggerRender} />
        )}
        <PointerSheetSurface
          {...contentProps}
          instantReducedMotion
          render={<div role={role} />}
        >
          <ConfirmDialogBody
            {...props}
            sheet
            viewingDetails={viewingDetails}
            onViewingDetailsChange={setViewingDetails}
            onDraftChange={onDraftChange}
          />
        </PointerSheetSurface>
      </Drawer>
    );
  }

  return (
    <Dialog
      {...rootProps}
      open={visible}
      presentation="dialog"
      modal
      closeOnOutsidePress
      onOpenChange={forwardOpenChange}
      onOpenChangeComplete={completeOpenChange}
    >
      {triggerRender && (
        <DialogTrigger ref={bindTrigger} render={triggerRender} />
      )}
      <DialogBackdrop />
      <DialogContent {...contentProps} render={<div role={role} />}>
        <ConfirmDialogBody
          {...props}
          stackedActions={full || phone === true}
          viewingDetails={viewingDetails}
          onViewingDetailsChange={setViewingDetails}
          onDraftChange={onDraftChange}
        />
      </DialogContent>
    </Dialog>
  );
}

function renderDetailSections(sections: readonly ConfirmDialogSection[]) {
  return sections.map(
    ({ heading, id = heading, content, contentStyle, rows }) => (
      <section
        key={id}
        className={styles.detailSection}
        data-content-style={contentStyle}
      >
        {heading && <h3>{heading}</h3>}
        {content}
        {rows && rows.length > 0 && (
          <dl className={styles.detailRows}>
            {rows.map(([label, value, rowId]) => (
              <div key={typeof label === "string" ? (rowId ?? label) : rowId}>
                <InlineOverflow as="dt">{label}</InlineOverflow>
                <InlineOverflow as="dd">{value}</InlineOverflow>
              </div>
            ))}
          </dl>
        )}
      </section>
    ),
  );
}

function ConfirmDialogBody(
  props: ConfirmDialogBodyProps & {
    alertController?: boolean;
    sheet?: boolean;
    stackedActions?: boolean;
    viewingDetails?: boolean;
    onViewingDetailsChange?: (open: boolean) => void;
    onDraftChange?: (hasDraft: boolean) => void;
  },
) {
  const t = useTranslations();
  const stacked = props.sheet || props.stackedActions;
  const Close = props.sheet
    ? DrawerClose
    : props.alertController
      ? AlertDialogClose
      : DialogClose;
  const Description = props.sheet
    ? DrawerDescription
    : props.alertController
      ? AlertDialogDescription
      : DialogDescription;
  const Title = props.sheet
    ? DrawerTitle
    : props.alertController
      ? AlertDialogTitle
      : DialogTitle;
  const {
    title,
    description,
    face,
    facts,
    details,
    changes,
    notice,
    children,
    consequences,
    effectsNote,
    secondaryAction,
    thirdAnswer,
    primaryAction,
    tone = "default",
    confirmLabel,
    confirmDisabled,
    confirmLoading,
    confirmLoadingLabel,
    cancelLabel,
    onConfirm,
    viewingDetails = false,
    onViewingDetailsChange,
    onDraftChange,
  } = props;
  const visibleDetails = (details ?? []).filter(
    (section) => section.content != null || (section.rows?.length ?? 0) > 0,
  );
  const hasDetails = visibleDetails.length > 0;
  const resolvedDetailsLabel = t("ui.patterns.confirmDialog.seeChanges");
  const resolvedDetailsTitle = t("ui.patterns.confirmDialog.whatChanges");
  const id = useId();
  const impact = props.layout === "impact";
  const overflow = useConfirmOverflow(impact || changes != null);
  const detailOverflow = useConfirmOverflow(changes != null);
  const confirmButton = useRef<HTMLButtonElement>(null);
  const backButton = useRef<HTMLButtonElement>(null);
  const detailsTrigger = useRef<HTMLButtonElement>(null);
  const titleRef = useRef<HTMLSpanElement>(null);
  const previousTitle = useRef(title);
  const hadDetailsOpen = useRef(false);
  const [typed, setTyped] = useState("");
  const [blurred, setBlurred] = useState(false);

  useEffect(() => {
    if (props.focusTitleOnChange && previousTitle.current !== title) {
      titleRef.current?.focus({ preventScroll: true });
    }
    previousTitle.current = title;
  }, [props.focusTitleOnChange, title]);

  useEffect(() => {
    onDraftChange?.(typed.length > 0);
  }, [onDraftChange, typed]);

  useEffect(() => {
    if (!props.sheet) return;
    if (viewingDetails) {
      hadDetailsOpen.current = true;
      backButton.current?.focus({ preventScroll: true });
    } else if (hadDetailsOpen.current) {
      hadDetailsOpen.current = false;
      detailsTrigger.current?.focus({ preventScroll: true });
    }
  }, [props.sheet, viewingDetails]);
  const confirmation =
    props.variant === "type-to-confirm"
      ? props
      : props.variant === "counted-effects"
        ? props.confirmation
        : undefined;
  const target = confirmation?.confirmationText;
  const [previousTarget, setPreviousTarget] = useState(target);
  if (impact && previousTarget !== target) {
    setPreviousTarget(target);
    setTyped("");
    setBlurred(false);
  }
  const normalize = (value: string): string | null =>
    confirmation?.normalizeValue
      ? confirmation.normalizeValue(value)
      : confirmation?.exactConfirmation
        ? value
        : confirmation?.inputMode === "email"
          ? value.trim()
          : value.trim().toLowerCase();
  const expected = normalize(confirmation?.confirmationText ?? "");
  const normalized = normalize(typed);
  const prefixMatches =
    expected !== null &&
    (normalized === null
      ? typed.length === 0
      : expected.startsWith(normalized));
  const blockedLabel =
    props.variant === "required-reason"
      ? props.blockedLabel
      : confirmation?.blockedLabel;
  const blocked = confirmation
    ? expected === null ||
      expected.length === 0 ||
      normalized === null ||
      normalized !== expected
    : props.variant === "required-reason" && !props.reasonFilled;
  const showMismatch = blurred && !prefixMatches;
  const hasDescription = confirmation?.confirmationDescription != null;
  const describedBy =
    [
      hasDescription ? `${id}-description` : undefined,
      showMismatch ? `${id}-mismatch` : undefined,
    ]
      .filter(Boolean)
      .join(" ") || undefined;

  const headerClose =
    props.sheet &&
    props.layout === "membership-departure" &&
    props.closeInHeader;
  const answerDisabled = blocked || confirmDisabled || confirmLoading === true;
  const answerDescription =
    answerDisabled &&
    [describedBy, notice != null ? `${id}-notice` : undefined]
      .filter(Boolean)
      .join(" ");
  const cancelDisabled = confirmLoading === true;
  const cancelAction = (
    <Close
      data-confirm-cancel=""
      {...(cancelDisabled
        ? { "aria-disabled": true, "data-disabled": "" }
        : undefined)}
      onClick={(event) => {
        if (cancelDisabled) event.preventDefault();
      }}
      render={<Button size="answer" variant="secondary" />}
    >
      {cancelLabel}
    </Close>
  );
  const confirmAction = confirmLabel != null && (
    <Close
      aria-describedby={answerDescription || undefined}
      value="confirm"
      action={onConfirm}
      onClick={(event) => {
        // A double click's second press may land on facts that just changed.
        if (answerDisabled || event.detail > 1) event.preventDefault();
      }}
      render={
        <Button
          ref={confirmButton}
          size="answer"
          disabled={blocked || confirmDisabled}
          loading={confirmLoading}
          loadingLabel={confirmLoadingLabel}
          focusableWhenDisabled={answerDisabled || confirmLoading !== undefined}
          variant={
            impact && blocked
              ? "secondary"
              : tone === "danger"
                ? "danger"
                : "primary"
          }
        />
      }
    >
      {blockedLabel != null ? (
        <span className={styles.actionLabels}>
          <span aria-hidden={!blocked}>{blockedLabel}</span>
          <span aria-hidden={blocked}>{confirmLabel}</span>
        </span>
      ) : (
        confirmLabel
      )}
    </Close>
  );

  const renderSections = (sections: readonly ConfirmDialogSection[]) =>
    sections.map(({ heading, id = heading, content, contentStyle, rows }) => (
      <section
        key={id}
        className={styles.effects}
        data-content-style={contentStyle}
      >
        {heading && <h3>{heading}</h3>}
        {content}
        {rows && rows.length > 0 && (
          <dl className={styles.counts}>
            {rows.map(([label, value, id]) => (
              <div key={typeof label === "string" ? (id ?? label) : id}>
                <InlineOverflow as="dt">{label}</InlineOverflow>
                <InlineOverflow as="dd">{value}</InlineOverflow>
              </div>
            ))}
          </dl>
        )}
      </section>
    ));
  const showDetailsView = Boolean(
    props.sheet && viewingDetails && (changes != null || hasDetails),
  );
  const desktopChanges = changes != null && !props.sheet;
  const desktopOpen = desktopChanges && viewingDetails;
  const pinConfirmation = impact || props.sheet || desktopChanges;
  const scrollEffectsNote = impact && props.sheet;
  const note = effectsNote != null && (
    <p className={styles.effectsNote}>{effectsNote}</p>
  );
  const question = (
    <Title
      aria-labelledby={`${id}-question`}
      className={styles.title}
      data-with-face={!showDetailsView && face != null ? "" : undefined}
    >
      {!showDetailsView && face != null && (
        <span className={styles.face}>{face}</span>
      )}
      <span
        id={`${id}-question`}
        ref={titleRef}
        tabIndex={props.focusTitleOnChange ? -1 : undefined}
      >
        {showDetailsView ? resolvedDetailsTitle : title}
      </span>
    </Title>
  );
  const summary = description != null && (
    <Description className={styles.summary}>{description}</Description>
  );
  const confirmationField = confirmation && (
    <div
      className={styles.confirmation}
      hidden={showDetailsView || undefined}
      data-drawer-no-drag=""
    >
      <Field>
        <FieldLabel htmlFor={id}>{confirmation.confirmationLabel}</FieldLabel>
        <div
          className={styles.inputFrame}
          data-exact={confirmation.exactConfirmation || undefined}
        >
          {!impact && confirmation.inputMode !== "email" && (
            <span className={styles.ghost} aria-hidden="true">
              <span>
                {confirmation.confirmationText.slice(0, typed.length)}
              </span>
              <span data-dimmed={prefixMatches ? undefined : ""}>
                {confirmation.confirmationText.slice(typed.length)}
              </span>
            </span>
          )}
          <Input
            dir={confirmation.inputMode === "email" ? "ltr" : "auto"}
            id={id}
            data-confirm-input=""
            className={styles.input}
            autoComplete="off"
            autoCapitalize="off"
            inputMode={confirmation.inputMode}
            required={confirmation.required}
            spellCheck={false}
            value={typed}
            aria-invalid={showMismatch || undefined}
            aria-describedby={describedBy}
            onChange={(event) => {
              const next = event.currentTarget.value;
              setTyped(next);
              confirmation.onValueChange?.(next);
              setBlurred(false);
            }}
            onBlur={() => {
              setBlurred(true);
            }}
            onKeyDown={(event) => {
              if (
                (props.variant !== "counted-effects" &&
                  !confirmation.confirmOnEnter) ||
                event.key !== "Enter" ||
                event.nativeEvent.isComposing
              )
                return;
              event.preventDefault();
              if (!answerDisabled) confirmButton.current?.click();
            }}
          />
        </div>
      </Field>
      {hasDescription && (
        <p className={styles.confirmationDescription} id={`${id}-description`}>
          {confirmation.confirmationDescription}
        </p>
      )}
      <div role="status">
        {showMismatch && (
          <Notice
            id={`${id}-mismatch`}
            tone="danger"
            className={styles.mismatch}
          >
            {confirmation.mismatchMessage}
          </Notice>
        )}
      </div>
    </div>
  );
  return (
    <>
      {props.layout === "membership-departure" && props.sheet ? (
        <DialogHeader
          className={styles.departureHeader}
          data-close={headerClose || undefined}
        >
          {question}
          {headerClose && cancelAction}
        </DialogHeader>
      ) : (
        question
      )}
      {desktopChanges && summary}
      {showDetailsView && (
        <div
          className={styles.detailsView}
          {...nativeFocusOriginProps}
          {...detailOverflow}
        >
          {changes ?? (
            <div className={styles.detailPanel}>
              {renderDetailSections(visibleDetails)}
            </div>
          )}
        </div>
      )}
      <div
        className={styles.details}
        hidden={showDetailsView || undefined}
        {...nativeFocusOriginProps}
        {...overflow}
      >
        {!desktopChanges && summary}
        {!desktopOpen && facts && facts.length > 0 && (
          <dl className={styles.facts}>
            {facts.map(([label, value, rowId]) => (
              <div key={typeof label === "string" ? (rowId ?? label) : rowId}>
                <InlineOverflow as="dt">{label}</InlineOverflow>
                <InlineOverflow as="dd">{value}</InlineOverflow>
              </div>
            ))}
          </dl>
        )}
        {props.variant === "counted-effects" && renderSections(props.sections)}
        {consequences}
        {desktopChanges && (
          <Disclosure open={desktopOpen} onOpenChange={onViewingDetailsChange}>
            <DisclosureTrigger
              variant="detail"
              className={styles.changesTrigger}
              disabled={confirmLoading === true}
            >
              {desktopOpen
                ? t("ui.patterns.confirmDialog.hideChanges")
                : resolvedDetailsLabel}
            </DisclosureTrigger>
            <DisclosurePanel className={styles.changesPanel}>
              {changes}
            </DisclosurePanel>
          </Disclosure>
        )}
        {secondaryAction}
        {props.variant === "required-reason" && props.reason}
        {!pinConfirmation && confirmationField}
        {hasDetails && !props.sheet && !desktopChanges && (
          <Disclosure className={styles.disclosure}>
            <DisclosureTrigger
              variant="detail"
              className={styles.disclosureTrigger}
            >
              {resolvedDetailsLabel}
            </DisclosureTrigger>
            <DisclosurePanel className={styles.disclosurePanel}>
              <div className={styles.detailPanel}>
                {renderDetailSections(visibleDetails)}
              </div>
            </DisclosurePanel>
          </Disclosure>
        )}
        {children}
        {scrollEffectsNote && note}
      </div>
      {showDetailsView && (
        <DialogFooter
          className={styles.actions}
          data-column=""
          data-drawer-no-drag=""
        >
          <Button
            ref={backButton}
            disabled={confirmLoading === true}
            size="answer"
            variant="secondary"
            onClick={() => {
              onViewingDetailsChange?.(false);
            }}
          >
            {t("ui.patterns.confirmDialog.back")}
          </Button>
        </DialogFooter>
      )}
      {(changes != null || hasDetails) && props.sheet && !showDetailsView && (
        <button
          ref={detailsTrigger}
          type="button"
          className={styles.sheetDetailsTrigger}
          disabled={confirmLoading === true}
          data-drawer-no-drag=""
          {...nativeFocusOriginProps}
          onClick={() => {
            if (confirmLoading === true) return;
            onViewingDetailsChange?.(true);
          }}
        >
          <span>{resolvedDetailsLabel}</span>
          <Icon icon={ChevronRight} className={styles.sheetDetailsChevron} />
        </button>
      )}
      {!scrollEffectsNote && note}
      {pinConfirmation && confirmationField}
      {notice != null && (
        <div
          id={`${id}-notice`}
          className={styles.notice}
          data-drawer-no-drag=""
        >
          {notice}
        </div>
      )}
      <DialogFooter
        className={styles.actions}
        data-column={stacked || undefined}
        data-drawer-no-drag=""
        hidden={showDetailsView || undefined}
      >
        {impact && props.sheet ? (
          <>
            {primaryAction ?? confirmAction}
            {!headerClose && cancelAction}
          </>
        ) : (
          <>
            {!headerClose && cancelAction}
            {primaryAction ?? confirmAction}
          </>
        )}
        {thirdAnswer != null && (
          <span
            className={styles.thirdAnswer}
            data-dialog-footer-aside=""
            inert={confirmLoading || undefined}
          >
            {thirdAnswer}
          </span>
        )}
      </DialogFooter>
    </>
  );
}

function useConfirmOverflow(fade: boolean) {
  const { ref: overflowRef, ...props } = useOverflowProps();
  const ref = useCallback(
    (element: HTMLDivElement | null) => {
      overflowRef(element);
      if (!element) return;
      const stop = fade ? observeBlockScrollEdges(element) : undefined;
      return () => {
        stop?.();
        element.removeAttribute("data-fade-before");
        element.removeAttribute("data-fade-after");
        overflowRef(null);
      };
    },
    [fade, overflowRef],
  );
  return { ...props, ref };
}
