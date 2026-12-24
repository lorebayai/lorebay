"use client";

import { Button } from "@lorebay/ui/button";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { Icon } from "@lorebay/ui/icon";
import { Seal } from "@lorebay/ui/seal";
import { Check } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { EmailAddress } from "../../../../shell/dialog-parts";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  AccountLink,
  AccountPasswordField,
  useRefusablePassword,
  AccountTextField,
  challengeNotice,
  ChallengeStatus,
  holdForChallenge,
  isChecking,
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
  const checking = isChecking(challenge);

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
  /** The names of the sign-in providers to try when nothing arrives. */
  providers?: readonly string[];
};

const eitherOf = new Intl.ListFormat("en", { type: "disjunction" });

export function SignUpEmailSentView({
  email,
  onChangeEmail,
  changeEmailForm,
  resend,
  notice,
  providers = [],
}: SignUpEmailSentViewProps) {
  return (
    <EmailSentView
      title="Check your email"
      resend={resend}
      notice={notice}
      after={
        providers.length > 0 && (
          <p>Nothing after a few minutes? Try {eitherOf.format(providers)}.</p>
        )
      }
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

type NewAccountDraft = { name: string; password: string };

export type ConfirmEmailLinkViewProps = {
  kind: keyof typeof confirmation;
  /** Asks for the name and password of the account the link creates. */
  newAccount?: {
    email: string;
    rule?: string;
    /** The name kept across a refusal. */
    name?: string;
    errors?: Partial<NewAccountDraft>;
    /** A new object for each answer that refused the password. */
    refused?: object;
  };
  busy?: boolean;
  offline?: boolean;
  notice?: AccountNotice;
  onConfirm: (account?: NewAccountDraft) => void;
  controls?: AccountFormControls;
  formAction?: AccountFormAction;
};

export function ConfirmEmailLinkView({
  kind,
  newAccount,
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
  const [name, setName] = useState(newAccount?.name ?? "");
  const [password, setPassword] = useRefusablePassword("", newAccount?.refused);

  return (
    <AccountFocused
      title={title}
      titleSize={kind === "recovery" ? "headline" : "section"}
      description={
        <FocusedPageLead>
          {newAccount ? (
            <>
              For <EmailAddress address={newAccount.email} />. Enter your name,
              choose a password and press Confirm. The link works once.
            </>
          ) : (
            lead
          )}
        </FocusedPageLead>
      }
      actionLayout="stack"
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          loading={busy}
          disabled={offline}
          loadingLabel="Confirming…"
          type={action || newAccount ? "submit" : "button"}
          form={action || newAccount ? formId : undefined}
          onClick={
            controls || newAccount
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
      {action && !newAccount && (
        <form id={formId} action={action} onSubmit={controls?.onSubmit} hidden>
          {controls?.hidden}
        </form>
      )}
      <AccountAlert offline={offline} notice={notice} />
      {newAccount && (
        <AccountForm
          id={formId}
          busy={busy || offline}
          errors={newAccount.errors}
          action={formAction}
          controls={controls}
          onSubmit={() => {
            onConfirm({ name, password });
          }}
        >
          {/* A password manager saves this address as the login, not the person's name. */}
          <input
            type="email"
            autoComplete="username"
            value={newAccount.email}
            readOnly
            hidden
          />
          <AccountTextField
            label="Name"
            name="name"
            autoComplete="name"
            value={name}
            onChange={setName}
            error={newAccount.errors?.name}
            readOnly={busy}
          />
          <AccountPasswordField
            label="Password"
            autoComplete="new-password"
            value={password}
            onChange={setPassword}
            error={newAccount.errors?.password}
            hint={newAccount.rule}
            readOnly={busy}
          />
        </AccountForm>
      )}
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
  /** Points to a newer link that may have been mailed. */
  newerEmail?: boolean;
  setupLink?: boolean;
  /** Where a signed-in person goes on, in place of a new link. */
  continueHref?: string;
  signInHref?: string;
};

export function ExpiredEmailLinkView({
  onSendNewLink,
  href,
  newerEmail,
  setupLink,
  continueHref,
  signInHref,
}: ExpiredEmailLinkViewProps) {
  const lines = [
    newerEmail && "If a newer email from us arrived, use its link.",
    setupLink && "If you signed up with a setup link, open it again.",
  ].filter(Boolean) as string[];
  const [label, target] = continueHref
    ? ["Continue", continueHref]
    : signInHref
      ? ["Sign in", signInHref]
      : ["Send a new link", href];
  return (
    <AccountFocused
      title="This link expired, or was used already"
      titleSize="section"
      description={
        lines.length > 0 ? <FocusedPageLead lines={lines} /> : undefined
      }
      actionLayout="stack"
      primaryAction={
        (target || onSendNewLink) && (
          <Button
            size="lg"
            variant="primary"
            render={target ? <a href={target} /> : undefined}
            onClick={target ? undefined : onSendNewLink}
          >
            {label}
          </Button>
        )
      }
    />
  );
}

export type SignUpUnfinishedViewProps = {
  /** The account store's own words. */
  sentence?: string;
  passwordUnsaved?: boolean;
  forgotPasswordHref?: string;
  signInHref?: string;
};

export function SignUpUnfinishedView({
  sentence,
  passwordUnsaved,
  forgotPasswordHref,
  signInHref,
}: SignUpUnfinishedViewProps) {
  const lines = [
    sentence,
    passwordUnsaved &&
      (forgotPasswordHref
        ? "Choose Forgot password to set a password."
        : "Try to sign in with the password you chose."),
  ].filter(Boolean) as string[];
  const href = forgotPasswordHref ?? signInHref;
  return (
    <AccountFocused
      title="Sign-up didn’t finish"
      titleSize="section"
      description={
        lines.length > 0 ? <FocusedPageLead lines={lines} /> : undefined
      }
      actionLayout="stack"
      primaryAction={
        href && (
          <Button size="lg" variant="primary" render={<a href={href} />}>
            {forgotPasswordHref ? "Forgot password" : "Sign in"}
          </Button>
        )
      }
    />
  );
}
