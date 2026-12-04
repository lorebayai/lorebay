"use client";

import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { QrCode } from "@lorebay/ui/qr-code";
import { useId, useRef } from "react";

import { SecondStepView } from "../../views/account/accounts/sign-in/second-step-view";
import {
  AccountAlert,
  AccountFocused,
} from "../../views/account/accounts/sign-up/account-parts";
import type { SecondStepResult } from "../actions/second-step";
import {
  DocumentContinuation,
  HiddenFields,
  refusalNotice,
} from "../auth/auth-forms";
import { useAuthSubmission } from "../auth/use-auth-submission";

type Props = {
  action: (
    previous: SecondStepResult | null,
    form: FormData,
  ) => Promise<SecondStepResult>;
  method: "authenticator" | "backup";
  methodHref: string;
  backHref: string;
  nextHref: string;
  waiting: boolean;
  backupCodesLeft: number;
  codeRules: { authenticator: string; backup: string };
};

export function SecondStepClient({
  action,
  method,
  methodHref,
  backHref,
  nextHref,
  waiting,
  backupCodesLeft,
  codeRules,
}: Props) {
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
  const formId = useId();
  const key = useRef<HTMLElement>(null);
  const backup = useRef<HTMLPreElement>(null);
  const value = result?.ok ? result.value : undefined;
  const setup = value?.kind === "set_up" ? value : result?.setup;
  const back = (
    <Button size="page-action" variant="ghost" render={<a href={backHref} />}>
      Back to sign in
    </Button>
  );

  if (value?.kind === "backup_codes") {
    const codes = value.codes.join("\n");
    return (
      <AccountFocused
        appearance="outcome"
        title="Save your backup codes"
        titleSize="section"
        description={
          <FocusedPageLead>
            Keep these somewhere safe. Each code works once.
          </FocusedPageLead>
        }
        primaryAction={
          <Button
            size="page-action"
            variant="primary"
            render={<a href={nextHref} />}
          >
            Continue
          </Button>
        }
      >
        <pre ref={backup}>{codes}</pre>
        <CopyButton
          text={codes}
          selectionRef={backup}
          label="Copy backup codes"
        />
      </AccountFocused>
    );
  }

  if (waiting || setup) {
    const otp = setup && URL.parse(setup.uri);
    const uri = otp && otp.protocol === "otpauth:" ? setup.uri : undefined;
    return (
      <AccountFocused
        appearance="outcome"
        title="Set up a new authenticator"
        titleSize="section"
        description={
          <FocusedPageLead>
            You signed in with a backup code. Set up your authenticator app
            again to continue.
          </FocusedPageLead>
        }
        primaryAction={
          <Button
            size="page-action"
            type="submit"
            form={formId}
            loading={pending}
            variant="primary"
          >
            Set up authenticator
          </Button>
        }
        secondaryAction={back}
      >
        <AccountAlert notice={refusalNotice(result)} />
        <form id={formId} action={formAction} onSubmit={onSubmit}>
          <HiddenFields values={{ intent: setup ? "finish" : "start" }} />
          {setup && (
            <>
              {uri && (
                <>
                  <QrCode
                    variant="authenticator"
                    value={uri}
                    aria-label="Authenticator setup QR code"
                  />
                  <p>
                    <a href={uri}>Open in your authenticator</a>
                  </p>
                </>
              )}
              <p>Or enter this key</p>
              <code ref={key}>{setup.secret.match(/.{1,4}/gu)?.join(" ")}</code>
              <CopyButton
                text={setup.secret}
                selectionRef={key}
                label="Copy setup key"
              />
              <label>
                <span>Code from your authenticator app</span>
                <input name="code" autoComplete="one-time-code" required />
              </label>
              <p>{codeRules.authenticator}</p>
            </>
          )}
        </form>
      </AccountFocused>
    );
  }

  const refusal = result?.ok === false ? result.detail : undefined;
  return (
    <>
      <DocumentContinuation
        href={value?.kind === "document" ? value.href : undefined}
      />
      <SecondStepView
        key={method}
        verification={{
          kind: pending
            ? "checking"
            : result?.ok === false
              ? "refused"
              : method === "backup" && backupCodesLeft === 0
                ? "lost-phone"
                : "ready",
        }}
        refusal={refusal}
        codeRules={codeRules}
        initialMethod={method}
        lastBackupCode={backupCodesLeft === 1}
        controls={{
          action: formAction,
          onSubmit,
          hidden: <HiddenFields values={{ intent: "verify", method }} />,
        }}
        methodHref={methodHref}
        backHref={backHref}
        onVerify={() => {}}
        onEdit={() => {}}
        onBack={() => {
          window.location.assign(backHref);
        }}
        onRetry={() => {
          window.location.reload();
        }}
      />
    </>
  );
}
