"use client";

import { useState, type ReactNode } from "react";
import {
  AccountAuthPanel,
  AccountLink,
  AccountTextField,
  type AccountNotice,
  type AccountFormControls,
  type AuthChallenge,
} from "../sign-up/account-parts";
import {
  EmailSentView,
  type EmailSentViewProps,
} from "../sign-up/email-link-view";
import type { AccountEntry } from "../sign-up/entry-context";

export type ForgotPasswordViewProps = {
  entry?: AccountEntry;
  error?: string;
  notice?: AccountNotice;
  offline?: boolean;
  busy?: boolean;
  onSubmit: (entry: AccountEntry & { email: string }) => void;
  onHostedStart?: (entry: AccountEntry) => void;
  onSignIn?: (entry: AccountEntry) => void;
  signInHref?: string | null;
  controls?: AccountFormControls;
  challenge?: AuthChallenge;
  challengeField?: ReactNode;
};

export function ForgotPasswordView({
  entry,
  error,
  notice,
  offline,
  busy,
  onSubmit,
  onHostedStart,
  onSignIn,
  signInHref,
  controls,
  challenge,
  challengeField,
}: ForgotPasswordViewProps) {
  const [email, setEmail] = useState(entry?.email ?? "");
  const currentEntry = { ...entry, email };

  return (
    <AccountAuthPanel
      title="Forgot your password?"
      errors={error}
      controls={controls}
      challenge={challenge}
      notice={notice}
      offline={offline}
      busy={busy ? "submit" : undefined}
      submitLabel={onHostedStart ? "Continue" : "Send the link"}
      loadingLabel={onHostedStart ? "Opening…" : "Sending the link…"}
      onSubmit={() => {
        if (onHostedStart) onHostedStart({ returnTo: entry?.returnTo });
        else onSubmit(currentEntry);
      }}
      footer={
        signInHref !== null &&
        (signInHref || onSignIn) && (
          <AccountLink
            href={signInHref}
            onClick={
              onSignIn &&
              (() => {
                onSignIn(currentEntry);
              })
            }
            disabled={busy}
          >
            Back to sign in
          </AccountLink>
        )
      }
    >
      {!onHostedStart && (
        <AccountTextField
          label="Email"
          name="email"
          type="email"
          autoComplete="email"
          value={email}
          onChange={setEmail}
          error={error}
          readOnly={busy}
        />
      )}
      {challengeField}
    </AccountAuthPanel>
  );
}

export type RecoveryEmailSentViewProps = Pick<
  EmailSentViewProps,
  "resend" | "challenge" | "notice"
> & {
  onSignIn?: () => void;
  signInHref?: string | null;
};

export function RecoveryEmailSentView({
  onSignIn,
  signInHref,
  ...props
}: RecoveryEmailSentViewProps) {
  return (
    <EmailSentView
      {...props}
      title="If an account uses that address, a link is on its way."
      after={
        signInHref !== null &&
        (signInHref || onSignIn) && (
          <p>
            <AccountLink href={signInHref} onClick={onSignIn}>
              Back to sign in
            </AccountLink>
          </p>
        )
      }
    />
  );
}
