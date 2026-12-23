"use client";

import { Button } from "@lorebay/ui/button";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { Icon } from "@lorebay/ui/icon";
import { Seal } from "@lorebay/ui/seal";
import { Check } from "lucide-react";
import { useId, type ReactNode } from "react";
import {
  AccountAlert,
  AccountFocused,
  AccountLink,
  challengeNotice,
  ChallengeStatus,
  holdForChallenge,
  type AccountFormAction,
  type AccountFormControls,
  type AccountNotice,
  type AuthChallenge,
} from "./account-parts";
import { retryMessage } from "./account-validation";
import styles from "./email-link-view.module.css";

export type ResendEmail = {
  status?: "sending" | "sent";
  disabled?: boolean;
  onResend: () => void;
  form?: string;
  failed?: boolean;
};

export type EmailSentViewProps = {
  title: string;
  children?: ReactNode;
  resend?: ResendEmail;
  challenge?: AuthChallenge;
  challengeField?: ReactNode;
  /** Replaces "Try again in a minute." after a failed resend. */
  notice?: AccountNotice;
  before?: ReactNode;
  after?: ReactNode;
};

export function EmailSentView({
  title,
  children,
  resend,
  challenge,
  challengeField,
  notice,
  before,
  after,
}: EmailSentViewProps) {
  const resendId = useId();
  const checking = challenge?.state === "checking";

  return (
    <AccountFocused
      title={title}
      trust={<Seal pose="email-sent" size="moment" />}
      description={children}
      status={
        resend?.status === "sent"
          ? "Sent again"
          : resend?.status === "sending"
            ? "Sending it again…"
            : undefined
      }
    >
      <AccountAlert
        notice={challengeNotice(challenge, {
          disabled: resend?.status === "sending",
          refusal:
            notice ?? (resend?.failed ? { message: retryMessage } : undefined),
          next: resendId,
        })}
      />
      {(resend || before || after) && (
        <div className={styles.lines}>
          {challengeField}
          {resend && <ChallengeStatus challenge={challenge} />}
          {before}
          {resend && (
            <p>
              Nothing came?{" "}
              {resend.status === "sent" ? (
                <span className={styles.sent}>
                  <Icon icon={Check} />
                  Sent again
                </span>
              ) : (
                <AccountLink
                  id={resendId}
                  onClick={() => {
                    if (!holdForChallenge(challenge)) resend.onResend();
                  }}
                  form={resend.form}
                  disabled={resend.disabled || resend.status === "sending"}
                  waiting={checking}
                >
                  {resend.status === "sending"
                    ? "Sending…"
                    : checking
                      ? "Checking…"
                      : "Send it again"}
                </AccountLink>
              )}
            </p>
          )}
          {after}
        </div>
      )}
    </AccountFocused>
  );
}

function ReceiptAddress({ email }: { email: string }) {
  return (
    <FocusedPageLead
      lines={[
        <>
          We sent a link to <strong className={styles.address}>{email}</strong>.
        </>,
        "Open it on any device.",
      ]}
    />
  );
}

export type SignUpEmailSentViewProps = {
  email: string;
  onChangeEmail?: () => void;
  changeEmailForm?: string;
  resend?: ResendEmail;
  notice?: AccountNotice;
};

export function SignUpEmailSentView({
  email,
  onChangeEmail,
  changeEmailForm,
  resend,
  notice,
}: SignUpEmailSentViewProps) {
  return (
    <EmailSentView
      title="Check your email"
      resend={resend}
      notice={notice}
      before={
        (onChangeEmail || changeEmailForm) && (
          <p>
            Wrong address?{" "}
            <AccountLink onClick={onChangeEmail} form={changeEmailForm}>
              Change it
            </AccountLink>
          </p>
        )
      }
    >
      <ReceiptAddress email={email} />
    </EmailSentView>
  );
}

export type SignInConfirmationSentViewProps = {
  email: string;
} & Pick<
  EmailSentViewProps,
  "resend" | "challenge" | "challengeField" | "notice"
>;

export function SignInConfirmationSentView({
  email,
  ...props
}: SignInConfirmationSentViewProps) {
  return (
    <EmailSentView {...props} title="Check your email">
      <ReceiptAddress email={email} />
    </EmailSentView>
  );
}

const confirmation = {
  sign_up: {
    title: "Confirm your email address",
    lead: "Press Confirm to finish. The link works once.",
  },
  sign_in: {
    title: "Confirm your sign-in",
    lead: "Press Confirm to finish signing in. The link works once.",
  },
  recovery: {
    title: "Set a new password",
    lead: "Press Confirm to go on. The link works once.",
  },
  email_change: {
    title: "Confirm your new email",
    lead: "Press Confirm to go on. The link works once.",
  },
};

export type ConfirmEmailLinkViewProps = {
  kind: keyof typeof confirmation;
  busy?: boolean;
  offline?: boolean;
  notice?: AccountNotice;
  onConfirm: () => void;
  controls?: AccountFormControls;
  formAction?: AccountFormAction;
};

export function ConfirmEmailLinkView({
  kind,
  busy,
  offline,
  notice,
  onConfirm,
  controls,
  formAction,
}: ConfirmEmailLinkViewProps) {
  const { title, lead } = confirmation[kind];
  const formId = useId();
  const action = controls?.action ?? formAction;

  return (
    <AccountFocused
      title={title}
      titleSize={kind === "recovery" ? "headline" : "section"}
      description={<FocusedPageLead>{lead}</FocusedPageLead>}
      actionLayout="stack"
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          loading={busy}
          disabled={offline}
          loadingLabel="Confirming…"
          type={action ? "submit" : "button"}
          form={action ? formId : undefined}
          onClick={
            controls
              ? undefined
              : (event) => {
                  if (formAction) event.preventDefault();
                  onConfirm();
                }
          }
        >
          Confirm
        </Button>
      }
    >
      {action && (
        <form id={formId} action={action} onSubmit={controls?.onSubmit} hidden>
          {controls?.hidden}
        </form>
      )}
      <AccountAlert offline={offline} notice={notice} />
    </AccountFocused>
  );
}

export type EmailChangeConfirmedViewProps = { confirmBoth?: boolean };

export function EmailChangeConfirmedView({
  confirmBoth,
}: EmailChangeConfirmedViewProps = {}) {
  return (
    <AccountFocused
      title={confirmBoth ? "Confirm your new email" : "Your email is confirmed"}
      titleSize="section"
      description={
        <FocusedPageLead>
          {confirmBoth
            ? "Confirmed. Now open the link we sent to your other email address."
            : "Your new email address is saved."}
        </FocusedPageLead>
      }
    />
  );
}

export type ExpiredEmailLinkViewProps = {
  onSendNewLink?: () => void;
  href?: string;
};

export function ExpiredEmailLinkView({
  onSendNewLink,
  href,
}: ExpiredEmailLinkViewProps) {
  return (
    <AccountFocused
      title="This link expired, or was used already"
      titleSize="section"
      actionLayout="stack"
      primaryAction={
        (href || onSendNewLink) && (
          <Button
            size="lg"
            variant="primary"
            render={href ? <a href={href} /> : undefined}
            onClick={href ? undefined : onSendNewLink}
          >
            Send a new link
          </Button>
        )
      }
    />
  );
}
