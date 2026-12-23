"use client";

import { Button } from "@lorebay/ui/button";
import type { SignInProviderLogo } from "@lorebay/ui/oauth-buttons";
import { useId, useState, type ReactNode } from "react";
import {
  AccountAuthPanel,
  AccountLink,
  AccountPasswordField,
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
  | { kind: "locked"; retryTime: string };

export function signInNotice(
  refusal: SignInRefusal,
  onResend?: () => void,
  resendFailed?: boolean,
  resendForm?: string,
  resendSentence?: string,
): AccountNotice {
  switch (refusal.kind) {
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
  providers: readonly AccountProvider[];
  providerLogos?: Readonly<Record<string, SignInProviderLogo>>;
  methods: AccountMethods;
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

export function SignInView({
  entry,
  providers,
  providerLogos,
  methods,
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
  const [password, setPassword] = useState(initialDraft?.password ?? "");
  const [attemptedLogin, setAttemptedLogin] = useState(login);
  const currentEntry = {
    ...entry,
    email: login.includes("@") ? login : undefined,
  };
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
      title={
        entry?.returnTo ? "Sign in to open this link" : "Sign in to Lorebay"
      }
      notice={refusalNotice ?? notice}
      noticeBeforeProviders={!offline && refusal?.kind === "allowlist"}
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
          logos={providerLogos}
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
        label={methods.password ? "Username or email" : "Email"}
        name="login"
        type={methods.password ? "text" : "email"}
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
