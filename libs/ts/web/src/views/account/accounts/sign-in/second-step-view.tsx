"use client";

import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { OtpInput } from "@lorebay/ui/otp-input";
import { BackupCodesPanel } from "@lorebay/ui/secret-once-field";
import { StepProgress } from "@lorebay/ui/steps";
import { Skeleton } from "@lorebay/ui/skeleton";
import { useTranslations } from "#translator";
import { useEffect, useId, useRef, useState, type RefObject } from "react";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  AccountTextField,
  type AccountFormControls,
  type AccountNotice,
} from "../sign-up/account-parts";
import type { AccountEntry } from "../sign-up/entry-context";
import { useEarlyCode } from "../use-early-code";
import styles from "./second-step-view.module.css";

type Method = "authenticator" | "backup";

type Verification =
  | { kind: "ready" | "checking" | "refused" }
  /** With a `value`, the refusal is about that code and goes once the person changes it. */
  | { kind: "wrong"; value?: string }
  | { kind: "locked"; retryTime?: string }
  | { kind: "lost-phone" | "loading" | "offline" | "unknown" | "no-access" };

export type SecondStepViewProps = {
  verification: Verification;
  codeRules?: { authenticator: string; backup: string };
  /** Uses the six-cell code input only when the account store is known to require six digits. */
  authenticatorFormat?: "six-digits";
  entry?: AccountEntry;
  initialMethod?: Method;
  initialCode?: string;
  lastBackupCode?: boolean;
  onVerify: (
    method: Method,
    code: string,
    entry?: AccountEntry,
  ) => void | Promise<void>;
  onEdit: () => void;
  onBack?: () => void;
  onRetry: () => void;
  methodHref?: string;
  backHref?: string;
  controls?: AccountFormControls;
  refusal?: string;
  focusKey?: unknown;
};

export function SecondStepView(props: SecondStepViewProps) {
  const t = useTranslations();
  const { verification, onBack, onRetry } = props;
  if (verification.kind === "unknown" || verification.kind === "no-access")
    return (
      <AddressStateView
        state={verification.kind}
        outside="standalone"
        onBack={onBack}
      />
    );
  if (verification.kind === "offline")
    return (
      <AddressStateView
        state="offline"
        outside="standalone"
        onRetry={onRetry}
        detail={t("web.account.secondStep.offlineDetail")}
      />
    );
  if (verification.kind === "loading") {
    return (
      <AccountFocused
        appearance="outcome"
        title={t("web.account.secondStep.title")}
        titleSize="section"
        aria-busy="true"
        status={t("web.account.secondStep.loading")}
      >
        <div className={styles.loading} aria-hidden="true">
          <Skeleton />
          <Skeleton shape="block" className={styles.actionShape} />
          <Skeleton shape="block" className={styles.actionShape} />
        </div>
      </AccountFocused>
    );
  }
  if (verification.kind === "locked" || verification.kind === "lost-phone") {
    return (
      <AccountFocused
        appearance="outcome"
        align="center"
        title={t("web.account.secondStep.title")}
        titleSize="section"
        actionLayout="stack"
        description={
          <span dir="auto">
            {verification.kind === "locked"
              ? verification.retryTime
                ? t("web.account.secondStep.locked", {
                    retryTime: verification.retryTime,
                  })
                : t("web.account.secondStep.lockedLater")
              : t("web.account.secondStep.lostPhone")}
          </span>
        }
        primaryAction={
          (props.backHref || onBack) && (
            <Button
              size="page-action"
              variant="primary"
              render={props.backHref ? <a href={props.backHref} /> : undefined}
              onClick={props.backHref ? undefined : onBack}
            >
              {t("web.account.secondStep.backToSignIn")}
            </Button>
          )
        }
      />
    );
  }
  return <SecondStepForm {...props} />;
}

export function SaveBackupCodesView({
  codes,
  copyable,
  nextHref,
  onContinue,
}: {
  codes: readonly string[];
  copyable?: boolean;
  nextHref: string;
  onContinue?: () => void;
}) {
  const t = useTranslations();
  const progressId = useId();
  return (
    <AccountFocused
      appearance="outcome"
      variant="leading"
      align="center"
      className={styles.backupReceipt}
      titleDescribedBy={copyable === false ? undefined : progressId}
      trust={
        copyable !== false && (
          <div className={styles.backupProgress}>
            <span>{t("web.account.security.setup.progress")}</span>
            <StepProgress step={3} total={3} id={progressId} />
          </div>
        )
      }
      title={t("web.account.secondStep.backupCodesTitle")}
      titleSize="section"
      description={
        <span className={styles.backupLead} dir="auto">
          {t("web.account.secondStep.backupCodesLead")}
        </span>
      }
      actionLayout="stack"
      primaryAction={
        <Button
          size="answer"
          variant="primary"
          render={<a href={nextHref} />}
          onClick={
            onContinue &&
            ((event) => {
              event.preventDefault();
              onContinue();
            })
          }
        >
          {t("web.account.secondStep.backupCodesSaved")}
        </Button>
      }
    >
      <BackupCodesPanel codes={codes} copyable={copyable} />
    </AccountFocused>
  );
}

export type SetUpAgainViewProps = {
  busy?: boolean;
  locked?: boolean;
  notice?: AccountNotice;
  controls: AccountFormControls;
  backHref?: string;
  formRef?: RefObject<HTMLFormElement | null>;
};

export function SetUpAgainView({
  busy,
  locked,
  notice,
  controls,
  backHref,
  formRef,
}: SetUpAgainViewProps) {
  const t = useTranslations();
  const formId = useId();
  return (
    <AccountFocused
      appearance="outcome"
      variant="leading"
      title={t("web.account.secondStep.setupTitle")}
      titleSize="section"
      description={
        <span dir="auto">{t("web.account.secondStep.setupLead")}</span>
      }
      actionLayout="stack"
      primaryAction={
        <Button
          size="page-action"
          type="submit"
          variant="primary"
          form={formId}
          loading={busy}
          disabled={locked}
        >
          {t("web.account.secondStep.setupSubmit")}
        </Button>
      }
      secondaryAction={
        backHref && (
          <Button
            size="page-action"
            variant="ghost"
            render={<a href={backHref} />}
          >
            {t("web.account.secondStep.backToSignIn")}
          </Button>
        )
      }
    >
      <AccountAlert notice={notice} />
      <form
        id={formId}
        ref={formRef}
        action={controls.action}
        onSubmit={controls.onSubmit}
        hidden
      >
        {controls.hidden}
      </form>
    </AccountFocused>
  );
}

function SecondStepForm({
  verification,
  codeRules,
  authenticatorFormat,
  entry,
  initialMethod = "authenticator",
  initialCode = "",
  lastBackupCode,
  onVerify,
  onEdit,
  controls,
  methodHref,
  refusal,
  focusKey,
}: SecondStepViewProps) {
  const t = useTranslations();
  const formId = useId();
  const [method, setMethod] = useState(initialMethod);
  const [authenticator, setAuthenticator] = useState(
    initialMethod === "authenticator" ? initialCode : "",
  );
  const [backup, setBackup] = useState(
    initialMethod === "backup" ? initialCode : "",
  );
  const pending = useRef<Promise<void>>(undefined);
  const autoSubmitted = useRef<string | undefined>(undefined);
  const pendingFormSubmit = useRef<string | undefined>(undefined);
  const usingBackup = method === "backup";
  const useSixDigits = !usingBackup && authenticatorFormat === "six-digits";
  const setCode = usingBackup ? setBackup : setAuthenticator;
  const early = useEarlyCode(setCode);
  const checking = verification.kind === "checking";
  const value = usingBackup ? backup : authenticator;
  const wrong =
    verification.kind === "wrong" &&
    (verification.value === undefined ||
      verification.value.trim() === value.trim());
  const canSubmit = value.trim().length > 0;
  const error = wrong
    ? (refusal ??
      t(
        usingBackup
          ? "web.account.secondStep.wrongBackup"
          : "web.account.secondStep.wrongAuthenticator",
      ))
    : undefined;

  useEffect(() => {
    if (!controls || !useSixDigits) return;
    const queued = pendingFormSubmit.current;
    if (!queued || value !== queued || checking) return;
    pendingFormSubmit.current = undefined;
    const form = document.getElementById(formId);
    if (form instanceof HTMLFormElement) form.requestSubmit();
  }, [checking, controls, formId, useSixDigits, value]);

  function submit(rawCode: string) {
    if (checking || pending.current) return;
    const attempt = onVerify(method, rawCode, entry);
    if (!attempt) return;
    pending.current = attempt;
    const clear = () => {
      if (pending.current === attempt) pending.current = undefined;
    };
    void attempt.then(clear, clear);
  }

  return (
    <AccountFocused
      appearance="outcome"
      align="center"
      title={t("web.account.secondStep.title")}
      titleSize="section"
      description={
        codeRules ? <span dir="auto">{codeRules[method]}</span> : undefined
      }
      actionLayout="stack"
      primaryAction={
        <Button
          size="page-action"
          type="submit"
          variant="primary"
          form={formId}
          disabled={checking || (!controls && !useSixDigits && !canSubmit)}
          loading={checking}
        >
          {t("web.account.secondStep.continue")}
        </Button>
      }
      secondaryAction={
        <Button
          size="page-action"
          variant="ghost"
          disabled={checking}
          render={methodHref ? <a href={methodHref} /> : undefined}
          onClick={
            methodHref
              ? undefined
              : () => {
                  setMethod(usingBackup ? "authenticator" : "backup");
                  onEdit();
                }
          }
        >
          {t(
            usingBackup
              ? "web.account.secondStep.useAuthenticator"
              : "web.account.secondStep.useBackup",
          )}
        </Button>
      }
    >
      {verification.kind === "refused" && (
        <Notice tone="warning" role="status">
          {refusal ?? t("web.account.secondStep.refused")}
        </Notice>
      )}
      {usingBackup && lastBackupCode && (
        <Notice tone="warning">
          {t("web.account.secondStep.lastBackupCode")}
        </Notice>
      )}
      <div ref={early} className={usingBackup ? undefined : styles.digits}>
        <AccountForm
          id={formId}
          errors={error}
          focusKey={focusKey}
          controls={controls}
          onSubmit={() => {
            if (canSubmit) submit(value);
          }}
        >
          {useSixDigits ? (
            <OtpInput
              key="otp"
              name="code"
              autoFocus
              autoComplete="one-time-code"
              aria-label={t("web.account.secondStep.authenticatorLabel")}
              value={value}
              readOnly={checking}
              status={checking ? "verifying" : wrong ? "wrong" : "idle"}
              message={error}
              onValueChange={(next) => {
                setCode(next);
                onEdit();
                if (next.length < 6) {
                  autoSubmitted.current = undefined;
                  pendingFormSubmit.current = undefined;
                  return;
                }
                if (autoSubmitted.current === next || checking) return;
                autoSubmitted.current = next;
                if (controls) {
                  pendingFormSubmit.current = next;
                } else {
                  submit(next);
                }
              }}
            />
          ) : (
            <AccountTextField
              key={method}
              label={t(
                usingBackup
                  ? "web.account.secondStep.backupLabel"
                  : "web.account.secondStep.authenticatorLabel",
              )}
              name="code"
              autoFocus
              autoComplete="one-time-code"
              value={value}
              readOnly={checking}
              error={error}
              onChange={(next) => {
                setCode(next);
                onEdit();
              }}
            />
          )}
        </AccountForm>
      </div>
    </AccountFocused>
  );
}
