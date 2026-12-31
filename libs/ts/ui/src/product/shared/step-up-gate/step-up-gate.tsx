"use client";

import { useTranslations } from "#translator";
import { Fingerprint, KeyRound } from "lucide-react";
import { useEffect, useRef, type ReactElement } from "react";
import type { Translate } from "../../../../messages";
import type { SignInProvider } from "../../../blocks/auth/oauth-buttons";
import { VendorMark } from "../../../brand/vendor-mark";
import { findProvider } from "../../../brand/vendor-mark/vendors";
import { Icon } from "../../../icon";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../../../patterns/phone-sheet";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
  DialogTrigger,
} from "../../../primitives/dialog";
import { Link } from "../../../primitives/link";
import { Notice } from "../../../primitives/notice";
import { useStepUpPhone } from "./use-step-up-phone";
import styles from "./step-up-gate.module.css";

export type StepUpGateState = "ask" | "waiting" | "failed" | "confirmed";

export type StepUpMethod =
  | { kind: "password" }
  | { kind: "oidc"; provider: SignInProvider }
  | { kind: "platform"; name: string }
  | { kind: "passkey" };

export interface StepUpGateLabels {
  title: string;
  /** Replaces the reason while the provider window is open. */
  waiting: string;
  failed: string;
  verify: string;
  verifying: string;
  switchAccount: string;
}

function methodPresentation(t: Translate, method: StepUpMethod) {
  switch (method.kind) {
    case "password":
      return {
        verify: t("ui.compositions.stepUpGate.passwordVerify"),
        verifying: t("ui.compositions.stepUpGate.passwordVerifying"),
        waiting: t("ui.compositions.stepUpGate.passwordWaiting"),
        mark: <Icon icon={KeyRound} />,
      };
    case "passkey":
      return {
        verify: t("ui.compositions.stepUpGate.passkeyVerify"),
        verifying: t("ui.compositions.stepUpGate.passkeyVerifying"),
        waiting: t("ui.compositions.stepUpGate.passkeyWaiting"),
        mark: <Icon icon={Fingerprint} />,
      };
    case "oidc":
    case "platform": {
      const { name } = method.kind === "oidc" ? method.provider : method;
      const id = method.kind === "oidc" ? method.provider.id : undefined;
      return {
        verify: t("ui.compositions.stepUpGate.providerVerify", { name }),
        verifying: t("ui.compositions.stepUpGate.providerVerifying", { name }),
        waiting: t("ui.compositions.stepUpGate.providerWaiting", { name }),
        mark: id !== undefined && findProvider(id) && (
          <span className={styles.providerChip}>
            <VendorMark vendor={id} kind="provider" />
          </span>
        ),
      };
    }
  }
}

export type StepUpGateProps = {
  open: boolean;
  state: StepUpGateState;
  method: StepUpMethod;
  account: { email: string; initials: string; image?: string };
  reason: string;
  confirmation: { title: string; cancelLabel: string; confirmLabel: string };
  trigger: ReactElement<Record<string, unknown>>;
  onOpenChange: (open: boolean) => void;
  onVerify: () => void;
  onSwitchAccount: () => void;
  /** Called only by the final destructive confirmation. */
  onConfirm: () => void;
  labels?: Partial<StepUpGateLabels>;
};

export function StepUpGate({
  open,
  state,
  method,
  account,
  reason,
  confirmation,
  trigger,
  onOpenChange,
  onVerify,
  onSwitchAccount,
  onConfirm,
  labels: customLabels,
}: StepUpGateProps) {
  const t = useTranslations();
  const { mark, ...methodLabels } = methodPresentation(t, method);
  const labels = {
    title: t("ui.compositions.stepUpGate.title"),
    failed: t("ui.compositions.stepUpGate.failed"),
    switchAccount: t("ui.compositions.stepUpGate.switchAccount"),
    ...methodLabels,
    ...customLabels,
  };
  const phone = useStepUpPhone();
  const confirmed = state === "confirmed";
  const waiting = state === "waiting";
  const title = confirmed ? confirmation.title : labels.title;
  const description = waiting ? labels.waiting : reason;
  const panel = useRef<HTMLDivElement>(null);

  const wasConfirmed = useRef(confirmed);

  useEffect(() => {
    // The focused verification control disappears on confirmation.
    if (open && confirmed && !wasConfirmed.current) {
      panel.current?.querySelector<HTMLElement>("[data-keep-setting]")?.focus();
    }
    wasConfirmed.current = confirmed;
  }, [confirmed, open]);

  const identity = !confirmed && (
    <span className={styles.identity}>
      <Avatar aria-hidden="true">
        {account.image && <AvatarImage src={account.image} alt="" />}
        <AvatarFallback>{account.initials}</AvatarFallback>
      </Avatar>
      <span>{account.email}</span>
    </span>
  );
  const verification = (
    <>
      {state === "failed" && (
        <Notice tone="warning" className={styles.failure} role="status">
          {labels.failed}
        </Notice>
      )}
      <div className={styles.verifyActions}>
        <Button
          variant="primary"
          size={phone ? "touch" : "lg"}
          className={styles.provider}
          disabled={waiting}
          focusableWhenDisabled
          onClick={() => {
            onVerify();
          }}
        >
          {waiting ? (
            labels.verifying
          ) : (
            <span className={styles.providerLabel}>
              {mark}
              {labels.verify}
            </span>
          )}
        </Button>
        <Link
          render={<button type="button" />}
          className={styles.switchAccount}
          onClick={onSwitchAccount}
        >
          {labels.switchAccount}
        </Link>
      </div>
    </>
  );
  const closeForConfirmation = () => {
    onConfirm();
    onOpenChange(false);
  };

  if (phone) {
    return (
      <PhoneSheet open={open} onOpenChange={onOpenChange}>
        <PhoneSheetTrigger render={trigger} />
        <PhoneSheetContent
          ref={panel}
          className={styles.sheet}
          initialFocus="content"
          title={title}
          reference={identity}
          context={
            !confirmed && (
              <span className={styles.phoneDescription} role="status">
                {description}
              </span>
            )
          }
        >
          {confirmed ? (
            <div className={styles.confirmActions}>
              <Button
                variant="danger"
                size="touch"
                onClick={closeForConfirmation}
              >
                {confirmation.confirmLabel}
              </Button>
              <PhoneSheetAction variant="secondary" data-keep-setting="">
                {confirmation.cancelLabel}
              </PhoneSheetAction>
            </div>
          ) : (
            verification
          )}
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  return (
    <Dialog presentation="dialog" open={open} onOpenChange={onOpenChange} modal>
      <DialogTrigger render={trigger} />
      <DialogBackdrop className={styles.backdrop} />
      <DialogContent
        ref={panel}
        className={styles.dialog}
        initialFocus="content"
      >
        {identity}
        <DialogTitle className={styles.title}>{title}</DialogTitle>
        {confirmed ? (
          <DialogFooter className={styles.confirmFooter}>
            <DialogClose
              data-keep-setting=""
              render={<Button size="page-action" />}
            >
              {confirmation.cancelLabel}
            </DialogClose>
            <Button
              size="page-action"
              variant="danger"
              onClick={closeForConfirmation}
            >
              {confirmation.confirmLabel}
            </Button>
          </DialogFooter>
        ) : (
          <>
            <DialogDescription
              className={styles.description}
              aria-live="polite"
            >
              {description}
            </DialogDescription>
            {verification}
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
