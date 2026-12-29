"use client";

import { useTranslations } from "#translator";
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
  focusKey?: unknown;
  notice?: AccountNotice;
  offline?: boolean;
  busy?: boolean;
  onSubmit: (entry: AccountEntry & { email: string }) => void;
  onSignIn?: (entry: AccountEntry) => void;
  signInHref?: string | null;
  controls?: AccountFormControls;
  challenge?: AuthChallenge;
  challengeField?: ReactNode;
};

export function ForgotPasswordView({
  entry,
  error,
  focusKey,
  notice,
  offline,
  busy,
  onSubmit,
  onSignIn,
  signInHref,
  controls,
  challenge,
  challengeField,
}: ForgotPasswordViewProps) {
  const t = useTranslations();
  const [email, setEmail] = useState(entry?.email ?? "");
  const currentEntry = { ...entry, email };

  return (
    <AccountAuthPanel
      align="center"
      title={t("web.account.forgotPassword.title")}
      errors={error}
      focusKey={focusKey}
      controls={controls}
      challenge={challenge}
      notice={notice}
      offline={offline}
      busy={busy ? "submit" : undefined}
      submitLabel={t("web.account.forgotPassword.submit")}
      loadingLabel={t("web.account.forgotPassword.loading")}
      onSubmit={() => {
        onSubmit(currentEntry);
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
            {t("web.account.forgotPassword.backToSignIn")}
          </AccountLink>
        )
      }
    >
      <AccountTextField
        label={t("web.account.forgotPassword.emailLabel")}
        name="email"
        type="email"
        autoComplete="email"
        value={email}
        onChange={setEmail}
        error={error}
        readOnly={busy}
      />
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
  const t = useTranslations();
  return (
    <EmailSentView
      {...props}
      title={t("web.account.emailLink.checkYourEmail")}
      after={
        signInHref !== null &&
        (signInHref || onSignIn) && (
          <p>
            <AccountLink href={signInHref} onClick={onSignIn}>
              {t("web.account.forgotPassword.backToSignIn")}
            </AccountLink>
          </p>
        )
      }
    >
      {t("web.account.forgotPassword.sentTitle")}
    </EmailSentView>
  );
}
