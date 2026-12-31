"use client";

import { Check, Lock, TriangleAlert, type LucideIcon } from "lucide-react";
import {
  useId,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
  DialogTrigger,
  type DialogContentProps,
} from "../../primitives/dialog";
import { DrawerClose, DrawerDescription } from "../../primitives/drawer";
import { Input } from "../../primitives/input";
import { Spinner } from "../../primitives/spinner";
import { Tray, TrayHeader } from "../../primitives/tray";
import { ConfirmDialog, type ConfirmDialogProps } from "../confirm-dialog";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../phone-sheet";
import styles from "./danger-zone.module.css";

export type DangerZoneProps = {
  children: ReactNode;
  title: ReactNode;
  icon?: LucideIcon;
};

export function DangerZone({ children, title, icon }: DangerZoneProps) {
  const headingId = useId();
  return (
    <Tray aria-labelledby={headingId}>
      <TrayHeader
        icon={icon ?? TriangleAlert}
        heading={<h2 id={headingId}>{title}</h2>}
      />
      <Card size="tight">
        <div className={styles.rows}>{children}</div>
      </Card>
    </Tray>
  );
}

export function DangerZoneBlocked({ children }: { children: ReactNode }) {
  return (
    <span className={styles.blocked}>
      <Icon icon={Lock} className={styles.smallIcon} />
      <span>{children}</span>
    </span>
  );
}

export type DangerZoneConsequence = {
  id: string;
  label: ReactNode;
  content: ReactNode;
};

export function DangerZoneConsequences({
  rows,
}: {
  rows: readonly DangerZoneConsequence[];
}) {
  return (
    <dl className={styles.consequences}>
      {rows.map(({ id, label, content }) => (
        <div key={id}>
          <dt>{label}</dt>
          <dd>{content}</dd>
        </div>
      ))}
    </dl>
  );
}

export type DangerZoneCount = {
  id: string;
  label: ReactNode;
  value: ReactNode;
};

export function DangerZoneCounts({
  items,
}: {
  items: readonly DangerZoneCount[];
}) {
  if (!items.length) return null;
  return (
    <ul className={styles.counts} role="list">
      {items.map(({ id, label, value }) => (
        <li key={id}>
          <b>{value}</b>
          <span>{label}</span>
        </li>
      ))}
    </ul>
  );
}

type ConfirmationProps = {
  /** Use the identifier of the target whose consequences are shown. */
  targetId: string;
  trigger: ReactElement<Record<string, unknown>>;
  title: ReactNode;
  description?: ReactNode;
  children?: ReactNode;
  confirmLabel: ReactNode;
  cancelLabel: ReactNode;
  pendingLabel: string;
  errorMessage?: ReactNode;
  defaultOpen?: boolean;
  onConfirm: () => void | Promise<void>;
};

function useConfirmationAction(onConfirm: ConfirmationProps["onConfirm"]) {
  const [failed, setFailed] = useState(false);
  const [pending, setPending] = useState(false);
  const active = useRef<Promise<void> | null>(null);

  function run() {
    if (active.current) return active.current;
    setFailed(false);
    setPending(true);
    const operation = Promise.resolve()
      .then(onConfirm)
      .catch((error: unknown) => {
        setFailed(true);
        throw error;
      })
      .finally(() => {
        active.current = null;
        setPending(false);
      });
    active.current = operation;
    return operation;
  }

  function reset() {
    setFailed(false);
  }

  return { failed, pending, run, reset };
}

function ConfirmationError({ children }: { children: ReactNode }) {
  return (
    <p className={styles.error} role="alert">
      {children}
    </p>
  );
}

function PendingLabel({ children }: { children: string }) {
  return (
    <span className={styles.pendingLabel}>
      <Spinner />
      {children}
    </span>
  );
}

export type DangerZoneConfirmationProps = ConfirmationProps &
  Pick<ConfirmDialogProps, "tone" | "onOpenChangeComplete">;

export function DangerZoneConfirmation(props: DangerZoneConfirmationProps) {
  return <Confirmation key={props.targetId} {...props} />;
}

function Confirmation({
  trigger,
  title,
  description,
  children,
  confirmLabel,
  cancelLabel,
  pendingLabel,
  errorMessage,
  defaultOpen,
  tone,
  onConfirm,
  onOpenChangeComplete,
}: DangerZoneConfirmationProps) {
  const t = useTranslations();
  const action = useConfirmationAction(onConfirm);
  return (
    <ConfirmDialog
      trigger={trigger}
      title={title}
      description={description}
      confirmLabel={
        action.pending ? (
          <PendingLabel>{pendingLabel}</PendingLabel>
        ) : (
          confirmLabel
        )
      }
      cancelLabel={cancelLabel}
      pendingAnnouncement={pendingLabel}
      presentation="dialog"
      defaultOpen={defaultOpen}
      tone={tone}
      onConfirm={action.run}
      onOpenChange={(open) => {
        if (open) action.reset();
      }}
      onOpenChangeComplete={onOpenChangeComplete}
    >
      {children}
      {action.failed && (
        <ConfirmationError>
          {errorMessage ?? t("ui.compositions.dangerZone.error")}
        </ConfirmationError>
      )}
    </ConfirmDialog>
  );
}

export type DangerZoneTypedConfirmationProps = ConfirmationProps & {
  confirmationText: string;
  secondaryAction?: ReactNode;
  finalFocus?: DialogContentProps["finalFocus"];
};

export function DangerZoneTypedConfirmation(
  props: DangerZoneTypedConfirmationProps,
) {
  return (
    <TypedConfirmation
      key={`${String(props.targetId.length)}:${props.targetId}${props.confirmationText}`}
      {...props}
    />
  );
}

function TypedConfirmation({
  trigger,
  title,
  description,
  children,
  confirmLabel,
  cancelLabel,
  pendingLabel,
  errorMessage,
  defaultOpen,
  onConfirm,
  confirmationText,
  secondaryAction,
  finalFocus,
}: DangerZoneTypedConfirmationProps) {
  const t = useTranslations();
  const id = useId();
  const submit = useRef<HTMLButtonElement>(null);
  const [typed, setTyped] = useState("");
  const action = useConfirmationAction(onConfirm);
  const value = typed.trim();
  const matches = value.length > 0 && value === confirmationText;
  const lowercase = confirmationText.toLowerCase();
  const textTag = { v: (chunks: ReactNode) => <bdi>{chunks}</bdi> };
  const hint = matches
    ? t("ui.compositions.dangerZone.matches")
    : value && value.toLowerCase() === lowercase
      ? t.rich(
          confirmationText === lowercase
            ? "ui.compositions.dangerZone.useLowercase"
            : "ui.compositions.dangerZone.matchCapitalization",
          { text: confirmationText, ...textTag },
        )
      : t.rich("ui.compositions.dangerZone.typeToContinue", {
          text: confirmationText,
          ...textTag,
        });

  return (
    <Dialog
      defaultOpen={defaultOpen}
      presentation="dialog"
      closeOnOutsidePress
      pendingAnnouncement={pendingLabel}
      onOpenChange={(open) => {
        if (!open) return;
        setTyped("");
        action.reset();
      }}
    >
      <DialogTrigger render={trigger} />
      <DialogBackdrop />
      <DialogContent
        render={<div role="alertdialog" />}
        className={styles.typedDialog}
        initialFocus="[data-danger-zone-input]"
        finalFocus={finalFocus}
      >
        <header className={styles.dialogHeader}>
          <DialogTitle className={styles.dialogTitle}>{title}</DialogTitle>
          {description != null && (
            <DialogDescription className={styles.dialogDescription}>
              {description}
            </DialogDescription>
          )}
        </header>
        <div className={styles.dialogBody}>
          {children}
          {secondaryAction != null && (
            <div inert={action.pending || undefined}>{secondaryAction}</div>
          )}
          <div className={styles.confirmation}>
            <label htmlFor={id} className={styles.label}>
              {t.rich("ui.compositions.dangerZone.typeToConfirm", {
                text: confirmationText,
                code: (chunks) => <code>{chunks}</code>,
                ...textTag,
              })}
            </label>
            <Input
              id={id}
              dir="auto"
              data-danger-zone-input=""
              className={styles.input}
              aria-describedby={`${id}-hint`}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              readOnly={action.pending}
              value={typed}
              onChange={(event) => {
                setTyped(event.currentTarget.value);
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  if (matches && !action.pending) submit.current?.click();
                }
              }}
            />
            <p
              id={`${id}-hint`}
              className={styles.hint}
              data-matches={matches ? "" : undefined}
              role="status"
            >
              <Icon
                className={styles.smallIcon}
                icon={matches ? Check : Lock}
              />
              <span>{hint}</span>
            </p>
          </div>
          {action.failed && (
            <ConfirmationError>
              {errorMessage ?? t("ui.compositions.dangerZone.error")}
            </ConfirmationError>
          )}
        </div>
        <DialogFooter>
          <DialogClose className={styles.wrapButton} render={<Button />}>
            {cancelLabel}
          </DialogClose>
          <DialogClose
            ref={submit}
            className={styles.wrapButton}
            data-blocked={matches ? undefined : ""}
            disabled={!matches}
            onClick={(event) => {
              if (!matches) event.preventDefault();
            }}
            action={action.run}
            render={<Button variant="danger" focusableWhenDisabled />}
          >
            {action.pending ? (
              <PendingLabel>{pendingLabel}</PendingLabel>
            ) : (
              confirmLabel
            )}
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export type DangerZonePhoneConfirmationProps = ConfirmationProps & {
  finalFocus?: DialogContentProps["finalFocus"];
};

export function DangerZonePhoneConfirmation(
  props: DangerZonePhoneConfirmationProps,
) {
  return <PhoneConfirmation key={props.targetId} {...props} />;
}

function PhoneConfirmation({
  trigger,
  title,
  description,
  children,
  confirmLabel,
  cancelLabel,
  pendingLabel,
  errorMessage,
  defaultOpen,
  onConfirm,
  finalFocus,
}: DangerZonePhoneConfirmationProps) {
  const t = useTranslations();
  const action = useConfirmationAction(onConfirm);
  return (
    <PhoneSheet
      defaultOpen={defaultOpen}
      dismissible={!action.pending}
      pendingAnnouncement={pendingLabel}
      onOpenChange={(open, details) => {
        if (open) action.reset();
        else if (action.pending && details.reason !== "action")
          details.cancel();
      }}
    >
      <PhoneSheetTrigger render={trigger} />
      <PhoneSheetContent
        className={styles.phoneSheet}
        title={title}
        detail={
          <>
            {description != null && (
              <DrawerDescription className={styles.secondaryText}>
                {description}
              </DrawerDescription>
            )}
            {children}
            {action.failed && (
              <ConfirmationError>
                {errorMessage ?? t("ui.compositions.dangerZone.error")}
              </ConfirmationError>
            )}
          </>
        }
        variant="question"
        initialFocus="[data-danger-zone-stay]"
        finalFocus={finalFocus}
      >
        <DrawerClose
          className={styles.phoneAnswer}
          action={action.run}
          render={<Button variant="danger" size="touch" />}
        >
          {(state) =>
            state.pending ? (
              <PendingLabel>{pendingLabel}</PendingLabel>
            ) : (
              confirmLabel
            )
          }
        </DrawerClose>
        <PhoneSheetAction variant="secondary" data-danger-zone-stay="">
          {cancelLabel}
        </PhoneSheetAction>
      </PhoneSheetContent>
    </PhoneSheet>
  );
}
