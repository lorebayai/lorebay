"use client";

import { Button } from "@lorebay/ui/button";
import { Seal } from "@lorebay/ui/seal";
import { useTranslations } from "#translator";
import { useId, useState, type ReactNode } from "react";
import {
  AccountAuthPanel,
  AccountFocused,
  AccountLink,
  AccountPasswordField,
  useRefusablePassword,
  AccountProviders,
  AccountTextField,
  NoticeLink,
  providerRefusalNotice,
  type AccountBusy,
  type AccountFormControls,
  type AccountMethods,
  type AccountNotice,
  type AccountProvider,
  type AuthChallenge,
  type ProviderRefusal,
} from "../sign-up/account-parts";
import parts from "../sign-up/account-parts.module.css";
import { retryMessage } from "../sign-up/account-validation";
import type { AccountEntry } from "../sign-up/entry-context";

export type SignInDraft = {
  login: string;
  password: string;
};

export type SignInRefusal =
  | ProviderRefusal
  | { kind: "wrong-credentials"; login?: string }
  | { kind: "unconfirmed-email" }
  | { kind: "ended" }
  | { kind: "locked"; retryTime: string };

export function signInNotice(
  refusal: SignInRefusal,
  onResend?: () => void,
  resendFailed?: boolean,
  resendForm?: string,
  resendSentence?: string,
): AccountNotice {
  switch (refusal.kind) {
    case "ended":
      return {
        tone: "info",
        message: "This browser's sign-in ended. Sign in again.",
      };
    case "wrong-credentials": {
      const identifier = refusal.login?.includes("@") ? "email" : "username";
      return { message: `That ${identifier} and password don't match.` };
    }
    case "unconfirmed-email":
      return {
        tone: "warning",
        message: (
          <>
            Confirm your email first.{" "}
            {(onResend || resendForm) && (
              <NoticeLink onClick={onResend} form={resendForm}>
                Send it again
              </NoticeLink>
            )}
            {resendFailed && (
              <>
                {" "}
                <span>{resendSentence ?? retryMessage}</span>
              </>
            )}
          </>
        ),
      };
    case "locked":
      return {
        tone: "warning",
        message: `Too many tries. Try again at ${refusal.retryTime}.`,
      };
    default:
      return providerRefusalNotice(refusal);
  }
}

export type SignInViewProps = {
  entry?: AccountEntry;
  /** An export asked for this sign-in: a fresh one, or one to download it. */
  forExport?: "again" | "download";
  /** An action asked for a fresh sign-in. */
  fresh?: boolean;
  /** The browser's sign-in ended before arriving here. */
  ended?: boolean;
  providers: readonly AccountProvider[];
  methods: AccountMethods;
  /** The account store takes no username with a password. */
  emailOnly?: boolean;
  /** A new object for each answer that refused the password. */
  refused?: object;
  initialDraft?: Partial<SignInDraft>;
  errors?: Partial<SignInDraft>;
  refusal?: SignInRefusal;
  offline?: boolean;
  busy?: AccountBusy;
  challenge?: AuthChallenge;
  notice?: AccountNotice;
  onSubmit: (draft: SignInDraft, entry: AccountEntry) => void;
  onProvider: (provider: string, entry: AccountEntry) => void;
  onEmailLink?: (email: string, entry: AccountEntry) => void;
  onPasskey?: (entry: AccountEntry) => void;
  signUpHref?: string;
  onSignUp?: (entry: AccountEntry) => void;
  recoveryHref?: string;
  onForgotPassword?: (entry: AccountEntry) => void;
  onResendConfirmation?: () => void;
  resendFailed?: boolean;
  resendForm?: string;
  /** Why the resend failed, in the account store's words. */
  resendSentence?: string;
  controls?: AccountFormControls;
  providerForm?: string;
  challengeField?: ReactNode;
};

function signInTitle(
  entry: AccountEntry | undefined,
  forExport: SignInViewProps["forExport"],
  fresh: boolean | undefined,
  ended: boolean,
): string {
  if (forExport === "again") return "Sign in again to export";
  if (forExport === "download") return "Sign in to download this export";
  if (fresh) return "Sign in again to do this.";
  if (ended) return "Sign in to Lorebay";
  return entry?.returnTo ? "Sign in to open this link" : "Sign in to Lorebay";
}

export function SignInView({
  entry,
  forExport,
  fresh,
  ended = false,
  providers,
  methods,
  emailOnly,
  refused,
  initialDraft,
  errors,
  refusal,
  offline,
  busy,
  challenge,
  notice,
  onSubmit,
  onProvider,
  onEmailLink,
  onPasskey,
  signUpHref,
  onSignUp,
  recoveryHref,
  onForgotPassword,
  onResendConfirmation,
  resendFailed,
  resendForm,
  resendSentence,
  controls,
  providerForm,
  challengeField,
}: SignInViewProps) {
  const id = useId();
  const [login, setLogin] = useState(initialDraft?.login ?? entry?.email ?? "");
  const [password, setPassword] = useRefusablePassword(
    initialDraft?.password ?? "",
    refused,
  );
  const [attemptedLogin, setAttemptedLogin] = useState(login);
  const currentEntry = {
    ...entry,
    email: login.includes("@") ? login : undefined,
  };
  const takesUsername = methods.password && !emailOnly;
  const cannotSubmit = offline || busy !== undefined;
  const refusalNotice =
    refusal &&
    signInNotice(
      refusal.kind === "wrong-credentials"
        ? { ...refusal, login: refusal.login ?? attemptedLogin }
        : refusal,
      onResendConfirmation,
      resendFailed,
      resendForm,
      resendSentence,
    );
  const showForm = methods.password || methods.emailLink;
  const recovery = (recoveryHref || onForgotPassword) && (
    <AccountLink
      className={parts.recovery}
      href={recoveryHref}
      onClick={
        onForgotPassword &&
        (() => {
          onForgotPassword(currentEntry);
        })
      }
      disabled={busy !== undefined}
    >
      Forgot your password?
    </AccountLink>
  );
  const emailLink = (
    <Button
      size="lg"
      type={controls ? "submit" : "button"}
      form={controls ? id : undefined}
      name={controls ? "intent" : undefined}
      value={controls ? "email_link" : undefined}
      loading={busy === "email-link"}
      loadingLabel="Sending the link…"
      disabled={cannotSubmit || (!controls && !onEmailLink)}
      onClick={controls ? undefined : () => onEmailLink?.(login, currentEntry)}
    >
      Email me a sign-in link
    </Button>
  );

  return (
    <AccountAuthPanel
      title={signInTitle(
        entry,
        forExport,
        fresh,
        ended || refusal?.kind === "ended",
      )}
      notice={refusalNotice ?? notice}
      noticeBeforeProviders={
        !offline && (refusal?.kind === "allowlist" || refusal?.kind === "ended")
      }
      errors={errors}
      offline={offline}
      busy={busy}
      challenge={challenge}
      submitLabel={methods.password ? "Sign in" : "Email me a sign-in link"}
      submitIntent={methods.password ? "submit" : "email-link"}
      submitDisabled={!controls && !methods.password && !onEmailLink}
      controls={controls}
      formId={id}
      loadingLabel={methods.password ? "Signing in…" : "Sending the link…"}
      onSubmit={
        showForm
          ? () => {
              if (!methods.password) {
                onEmailLink?.(login, currentEntry);
                return;
              }
              setAttemptedLogin(login);
              onSubmit({ login, password }, currentEntry);
            }
          : undefined
      }
      providers={
        <AccountProviders
          choices={providers}
          form={providerForm}
          busy={busy}
          disabled={offline}
          divider={showForm || methods.passkey}
          onPick={(provider) => {
            onProvider(provider, currentEntry);
          }}
        />
      }
      alternative={
        <>
          {methods.password && methods.emailLink && emailLink}
          {methods.passkey && (
            <Button
              size="lg"
              type="button"
              disabled={cannotSubmit || !onPasskey}
              loading={busy === "passkey"}
              onClick={() => onPasskey?.(currentEntry)}
            >
              Sign in with a passkey
            </Button>
          )}
          {!methods.password && recovery}
        </>
      }
      footer={
        (signUpHref || onSignUp) && (
          <>
            New to Lorebay?{" "}
            <AccountLink
              href={signUpHref}
              onClick={
                onSignUp &&
                (() => {
                  onSignUp(currentEntry);
                })
              }
              disabled={busy !== undefined}
            >
              Sign up
            </AccountLink>
          </>
        )
      }
    >
      <AccountTextField
        label={takesUsername ? "Username or email" : "Email"}
        name="login"
        type={takesUsername ? "text" : "email"}
        autoComplete="username"
        value={login}
        onChange={setLogin}
        error={errors?.login}
        readOnly={busy !== undefined}
      />
      {methods.password && (
        <AccountPasswordField
          label="Password"
          autoComplete="current-password"
          value={password}
          onChange={setPassword}
          error={errors?.password}
          readOnly={busy !== undefined}
          aside={recovery}
        />
      )}
      {challengeField}
    </AccountAuthPanel>
  );
}

export type DownloadStartedViewProps = {
  downloadHref: string;
  continueHref: string;
};

export function DownloadStartedView({
  downloadHref,
  continueHref,
}: DownloadStartedViewProps) {
  const t = useTranslations();
  return (
    <AccountFocused
      appearance="outcome"
      title={t("web.account.downloadStarted.title")}
      trust={<Seal pose="approved" size="moment" />}
      actionLayout="stack"
      description={t("web.account.downloadStarted.description")}
      primaryAction={
        <Button
          size="page-action"
          variant="primary"
          render={<a href={continueHref} />}
        >
          {t("web.account.downloadStarted.continue", { brand: t("brand") })}
        </Button>
      }
      secondaryAction={
        <Button
          size="page-action"
          variant="ghost"
          render={<a href={downloadHref} />}
        >
          {t("web.account.downloadStarted.again")}
        </Button>
      }
    />
  );
}
