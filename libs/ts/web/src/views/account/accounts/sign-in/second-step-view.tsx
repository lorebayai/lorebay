"use client";

import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { BackupCodesPanel } from "@lorebay/ui/secret-once-field";
import { Skeleton } from "@lorebay/ui/skeleton";
import { useId, useRef, useState } from "react";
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
  | { kind: "locked"; retryTime: string }
  | { kind: "lost-phone" | "loading" | "offline" | "unknown" | "no-access" };

export type SecondStepViewProps = {
  verification: Verification;
  codeRules?: { authenticator: string; backup: string };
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
};

export function SecondStepView(props: SecondStepViewProps) {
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
        detail="Connect to the internet and try again."
      />
    );
  if (verification.kind === "loading") {
    return (
      <AccountFocused
        appearance="outcome"
        title="One more step"
        titleSize="section"
        aria-busy="true"
        status="Loading"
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
        title="One more step"
        titleSize="section"
        actionLayout="stack"
        primaryAction={
          (props.backHref || onBack) && (
            <Button
              size="page-action"
              variant="primary"
              render={props.backHref ? <a href={props.backHref} /> : undefined}
              onClick={props.backHref ? undefined : onBack}
            >
              Back to sign in
            </Button>
          )
        }
      >
        <p className={styles.lead} dir="auto">
          {verification.kind === "locked"
            ? `Too many tries. Try again at ${verification.retryTime}.`
            : "You have no backup codes left."}
        </p>
      </AccountFocused>
    );
  }
  return <SecondStepForm {...props} />;
}

export function SaveBackupCodesView({
  codes,
  copyable,
  nextHref,
}: {
  codes: readonly string[];
  copyable?: boolean;
  nextHref: string;
}) {
  return (
    <AccountFocused
      appearance="outcome"
      title="Save your backup codes"
      titleSize="section"
      actionLayout="stack"
      primaryAction={
        <Button
          size="page-action"
          variant="primary"
          render={<a href={nextHref} />}
        >
          I saved them
        </Button>
      }
    >
      <p className={styles.lead} dir="auto">
        Each code signs you in once if you lose your phone. You’ll only see
        these codes now.
      </p>
      <BackupCodesPanel codes={codes} copyable={copyable} />
    </AccountFocused>
  );
}

export type SetUpAgainViewProps = {
  busy?: boolean;
  notice?: AccountNotice;
  controls: AccountFormControls;
  backHref?: string;
};

export function SetUpAgainView({
  busy,
  notice,
  controls,
  backHref,
}: SetUpAgainViewProps) {
  const formId = useId();
  return (
    <AccountFocused
      appearance="outcome"
      title="Set up a new authenticator"
      titleSize="section"
      actionLayout="stack"
      primaryAction={
        <Button
          size="page-action"
          type="submit"
          variant="primary"
          form={formId}
          loading={busy}
        >
          Set up authenticator
        </Button>
      }
      secondaryAction={
        backHref && (
          <Button
            size="page-action"
            variant="ghost"
            render={<a href={backHref} />}
          >
            Back to sign in
          </Button>
        )
      }
    >
      <p className={styles.lead} dir="auto">
        You signed in with a backup code. Set up your authenticator app again to
        continue.
      </p>
      <AccountAlert notice={notice} />
      <form
        id={formId}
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
  entry,
  initialMethod = "authenticator",
  initialCode = "",
  lastBackupCode,
  onVerify,
  onEdit,
  controls,
  methodHref,
  refusal,
}: SecondStepViewProps) {
  const formId = useId();
  const [method, setMethod] = useState(initialMethod);
  const [authenticator, setAuthenticator] = useState(
    initialMethod === "authenticator" ? initialCode : "",
  );
  const [backup, setBackup] = useState(
    initialMethod === "backup" ? initialCode : "",
  );
  const pending = useRef<Promise<void>>(undefined);
  const usingBackup = method === "backup";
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
      (usingBackup
        ? "That backup code didn’t work."
        : "That code didn’t work. Enter the newest code from your app."))
    : undefined;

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
      title="One more step"
      titleSize="section"
      actionLayout="stack"
      primaryAction={
        <Button
          size="page-action"
          type="submit"
          variant="primary"
          form={formId}
          disabled={checking || (!controls && !canSubmit)}
          loading={checking}
        >
          Continue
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
          {usingBackup ? "Use an authenticator code" : "Use a backup code"}
        </Button>
      }
    >
      {codeRules && (
        <p className={styles.lead} dir="auto">
          {codeRules[method]}
        </p>
      )}
      {verification.kind === "refused" && (
        <Notice tone="warning" role="status">
          {refusal ?? "We couldn’t check the code. Try again."}
        </Notice>
      )}
      {usingBackup && lastBackupCode && (
        <Notice tone="warning">
          This is your last backup code. You’ll need to set up a new
          authenticator to finish signing in.
        </Notice>
      )}
      <div ref={early} className={usingBackup ? undefined : styles.digits}>
        <AccountForm
          id={formId}
          errors={error}
          controls={controls}
          onSubmit={() => {
            if (canSubmit) submit(value);
          }}
        >
          <AccountTextField
            key={method}
            label={usingBackup ? "Backup code" : "Authenticator code"}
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
        </AccountForm>
      </div>
    </AccountFocused>
  );
}
