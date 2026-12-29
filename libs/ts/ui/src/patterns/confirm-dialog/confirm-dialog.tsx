"use client";

import {
  DrawerClose,
  DrawerDescription,
  DrawerTitle,
  DrawerTrigger,
} from "@ui-sdk/react/drawer";
import {
  useCallback,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { useTranslations } from "#translator";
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
import { Icon } from "../../icon";
import { IconButton } from "../../primitives/icon-button";
import { Input } from "../../primitives/input";
import { Notice } from "../../primitives/notice";
import {
  usePhonePreference,
  useSheetPreference,
} from "../../primitives/popover/use-opens-as-sheet";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { InlineOverflow } from "../../styles/inline-overflow";
import { useOverflowProps } from "../../styles/overflow";
import styles from "./confirm-dialog.module.css";

export interface ConfirmDialogSection {
  id?: string;
  heading: string;
  content?: ReactNode;
  contentStyle?: "plain";
  rows?: readonly (
    | readonly [label: string, value: ReactNode, id?: string]
    | readonly [label: ReactElement, value: ReactNode, id: string]
  )[];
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
}

export interface ConfirmDialogSummaryRow {
  id?: string;
  label: ReactNode;
  value: ReactNode;
}

type ConfirmationCase =
  | { variant?: "with-consequences" }
  | {
      variant: "counted-effects";
      sections: readonly ConfirmDialogSection[];
      confirmation?: TypedConfirmation;
    }
  | {
      variant: "summary";
      width?: "question" | "reading";
      phoneSummary?: ReactNode;
      phoneSummaryRows?: readonly ConfirmDialogSummaryRow[];
      alwaysVisible?: ReactNode;
      summaryRows?: readonly ConfirmDialogSummaryRow[];
      disclosureLabel?: ReactNode;
      disclosureSections?: readonly ConfirmDialogSection[];
      phoneBackLabel?: ReactNode;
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
  consequences?: ReactNode;
  secondaryAction?: ReactNode;
  children?: ReactNode;
  confirmLabel: ReactNode;
  confirmDisabled?: boolean;
  /** Set only while the call is in flight. Passing it, even as false, keeps a disabled confirm button focusable. */
  confirmLoading?: boolean;
  /** Kept beside the spinner while the call is in flight. */
  confirmLoadingLabel?: string;
  cancelLabel: ReactNode;
  tone?: "default" | "danger";
  layout?: "sectioned" | "membership-departure";
  onConfirm?: DialogCloseProps["action"];
};

export type ConfirmDialogProps = Omit<AlertDialogProps, "children"> & {
  presentation?: DialogProps["presentation"] | "full";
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
  const smallTouchScreen = useSheetPreference();
  const phone = usePhonePreference();
  const automatic = !presentation || presentation === "auto";
  const wantsSheet =
    presentation === "sheet" || (automatic && smallTouchScreen === true);
  const [localOpen, setLocalOpen] = useState(defaultOpen ?? false);
  const visible = open ?? localOpen;
  const [openAsSheet, setOpenAsSheet] = useState<boolean>();
  if (
    !controller &&
    visible &&
    openAsSheet === undefined &&
    (!automatic || smallTouchScreen !== undefined)
  ) {
    setOpenAsSheet(wantsSheet);
  }
  const sheet = openAsSheet ?? wantsSheet;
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
    if (details.reason === "outside-press") {
      details.cancel();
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
    }
    onOpenChangeComplete?.(nextOpen);
  }
  const initialFocus =
    props.variant === "type-to-confirm" ||
    (props.variant === "summary" && !!props.confirmation)
      ? "[data-confirm-input]"
      : "[data-confirm-cancel]";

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
    "data-width":
      props.variant === "summary" ? (props.width ?? "question") : undefined,
    "data-full": full ? "" : undefined,
    "data-typed":
      (props.variant === "counted-effects" || props.variant === "summary") &&
      !!props.confirmation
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
        onOpenChangeComplete={onOpenChangeComplete}
      >
        {triggerRender && <AlertDialogTrigger render={triggerRender} />}
        <AlertDialogBackdrop />
        <AlertDialogContent {...contentProps} data-presentation="dialog">
          <ConfirmDialogBody
            {...props}
            alertController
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
        closeOnOutsidePress={false}
        onOpenChange={forwardOpenChange}
        onOpenChangeComplete={completeOpenChange}
      >
        {triggerRender && (
          <DrawerTrigger ref={bindTrigger} render={triggerRender} />
        )}
        <PointerSheetSurface
          {...contentProps}
          render={<div role="alertdialog" />}
        >
          <ConfirmDialogBody
            {...props}
            sheet
            showSheetClose={
              presentation === "sheet" && props.variant !== "summary"
            }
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
      closeOnOutsidePress={false}
      onOpenChange={forwardOpenChange}
      onOpenChangeComplete={completeOpenChange}
    >
      {triggerRender && (
        <DialogTrigger ref={bindTrigger} render={triggerRender} />
      )}
      <DialogBackdrop />
      <DialogContent {...contentProps} render={<div role="alertdialog" />}>
        <ConfirmDialogBody {...props} stackedActions={full || phone === true} />
      </DialogContent>
    </Dialog>
  );
}

function ConfirmDialogBody(
  props: ConfirmDialogBodyProps & {
    alertController?: boolean;
    sheet?: boolean;
    stackedActions?: boolean;
    showSheetClose?: boolean;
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
    children,
    consequences,
    secondaryAction,
    tone = "default",
    confirmLabel,
    confirmDisabled,
    confirmLoading,
    confirmLoadingLabel,
    cancelLabel,
    onConfirm,
  } = props;
  const id = useId();
  const overflow = useOverflowProps();
  const detailOverflow = useOverflowProps();
  const confirmButton = useRef<HTMLButtonElement>(null);
  const [typed, setTyped] = useState("");
  const [blurred, setBlurred] = useState(false);
  const confirmation =
    props.variant === "type-to-confirm"
      ? props
      : props.variant === "counted-effects" || props.variant === "summary"
        ? props.confirmation
        : undefined;
  const summary = props.variant === "summary" ? props : undefined;
  const [detailOpen, setDetailOpen] = useState(false);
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
      render={<Button size="page-action" variant="secondary" />}
    >
      {cancelLabel}
    </Close>
  );
  const confirmAction = (
    <Close
      {...(blocked ? { "aria-disabled": true, "data-blocked": "" } : undefined)}
      value="confirm"
      action={onConfirm}
      onClick={(event) => {
        if (blocked) event.preventDefault();
      }}
      render={
        <Button
          ref={confirmButton}
          size="page-action"
          disabled={confirmDisabled}
          loading={confirmLoading}
          loadingLabel={confirmLoadingLabel}
          focusableWhenDisabled={confirmLoading !== undefined}
          variant={
            blocked ? "secondary" : tone === "danger" ? "danger" : "primary"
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
  const disclosureSections = summary?.disclosureSections ?? [];
  const hasDisclosure = disclosureSections.length > 0;
  const disclosureLabel =
    summary?.disclosureLabel ?? t("ui.patterns.confirmDialog.seeWhatChanges");
  const backLabel =
    summary?.phoneBackLabel ?? t("ui.patterns.confirmDialog.back");
  const shownSummaryRows = props.sheet
    ? (summary?.phoneSummaryRows ?? summary?.summaryRows)
    : summary?.summaryRows;
  const bodyDescription =
    props.sheet && summary?.phoneSummary !== undefined
      ? summary.phoneSummary
      : description;

  return (
    <>
      {props.layout === "membership-departure" && props.showSheetClose ? (
        <DialogHeader className={styles.departureHeader}>
          <Title className={styles.title}>{title}</Title>
          <DrawerClose
            data-drawer-no-drag=""
            render={
              <IconButton
                icon={X}
                label={t("ui.patterns.confirmDialog.close")}
                size="touch"
              />
            }
          />
        </DialogHeader>
      ) : (
        <Title className={styles.title}>{title}</Title>
      )}
      <div className={styles.details} {...nativeFocusOriginProps} {...overflow}>
        {bodyDescription != null && (
          <Description className={styles.summary}>
            {bodyDescription}
          </Description>
        )}
        {summary?.alwaysVisible}
        {summary && (shownSummaryRows?.length ?? 0) > 0 && (
          <dl className={styles.summaryList}>
            {shownSummaryRows?.map((row, index) => (
              <div
                key={
                  row.id ?? (typeof row.label === "string" ? row.label : index)
                }
              >
                <InlineOverflow as="dt">{row.label}</InlineOverflow>
                <InlineOverflow as="dd">{row.value}</InlineOverflow>
              </div>
            ))}
          </dl>
        )}
        {summary && !props.sheet && hasDisclosure && (
          <Disclosure className={styles.summaryDisclosure}>
            <DisclosureTrigger variant="detail">
              {disclosureLabel}
            </DisclosureTrigger>
            <DisclosurePanel>
              <div className={styles.disclosureBody}>
                {renderSections(disclosureSections)}
              </div>
            </DisclosurePanel>
          </Disclosure>
        )}
        {props.variant === "counted-effects" && renderSections(props.sections)}
        {consequences}
        {secondaryAction}
        {props.variant === "required-reason" && props.reason}
        {confirmation && (
          <div className={styles.confirmation}>
            <Field>
              <FieldLabel htmlFor={id}>
                {confirmation.confirmationLabel}
              </FieldLabel>
              <div
                className={styles.inputFrame}
                data-exact={confirmation.exactConfirmation || undefined}
              >
                {confirmation.inputMode !== "email" && (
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
                        props.variant !== "summary") ||
                      event.key !== "Enter" ||
                      event.nativeEvent.isComposing
                    )
                      return;
                    event.preventDefault();
                    if (!blocked) confirmButton.current?.click();
                  }}
                />
              </div>
            </Field>
            {hasDescription && (
              <p
                className={styles.confirmationDescription}
                id={`${id}-description`}
              >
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
        )}
        {children}
      </div>
      <DialogFooter
        className={styles.actions}
        data-column={stacked || undefined}
        data-equal={summary && !stacked ? "" : undefined}
        data-drawer-no-drag=""
      >
        {summary && stacked ? (
          <>
            {confirmAction}
            {cancelAction}
            {hasDisclosure && (
              <Drawer
                open={detailOpen}
                side="bottom"
                driver="pointer"
                modal
                onOpenChange={(open) => {
                  setDetailOpen(open);
                }}
              >
                <DrawerTrigger
                  render={
                    <button type="button" className={styles.phoneDetailTrigger}>
                      <span>{disclosureLabel}</span>
                      <Icon
                        icon={ChevronRight}
                        className={styles.phoneDetailChevron}
                      />
                    </button>
                  }
                />
                <PointerSheetSurface
                  className={cx(styles.content, styles.detailSheet)}
                  data-variant="summary-detail"
                  render={<div role="dialog" />}
                >
                  <div className={styles.detailSheetHeader}>
                    <DrawerClose
                      data-drawer-no-drag=""
                      render={
                        <button type="button" className={styles.backButton}>
                          <Icon
                            icon={ChevronLeft}
                            className={styles.backChevron}
                          />
                          <span>{backLabel}</span>
                        </button>
                      }
                    />
                    <DrawerTitle className={styles.detailSheetTitle}>
                      {disclosureLabel}
                    </DrawerTitle>
                  </div>
                  <div
                    className={styles.details}
                    {...nativeFocusOriginProps}
                    {...detailOverflow}
                  >
                    {renderSections(disclosureSections)}
                  </div>
                </PointerSheetSurface>
              </Drawer>
            )}
          </>
        ) : (
          <>
            {cancelAction}
            {confirmAction}
          </>
        )}
      </DialogFooter>
    </>
  );
}
