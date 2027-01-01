"use client";

import { Button } from "@lorebay/ui/button";
import { Seal } from "@lorebay/ui/seal";
import type { Translate } from "@lorebay/ui/messages";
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
import type { FreshSignInStep } from "../../../../shell/fresh-sign-in-steps";
import parts from "../sign-up/account-parts.module.css";
import { validation } from "../sign-up/account-validation";
import type { AccountEntry } from "../sign-up/entry-context";

export type SignInDraft = {
  login: string;
  password: string;
};

export type SignInRefusal =
  | ProviderRefusal
  | { kind: "wrong-credentials"; login?: string }
  | { kind: "unconfirmed-email" }
  | { kind: "ended"; passwordSave?: "refused" | "unconfirmed" }
  | { kind: "locked"; retryTime: string };

const stepTitles = {
  export: "web.account.signIn.titleExportAgain",
  "delete-account": "web.account.signIn.titleDeleteAccount",
  "change-email": "web.account.signIn.titleChangeEmail",
  "change-password": "web.account.signIn.titleChangePassword",
  "two-step": "web.account.signIn.titleTwoStep",
  token: "web.account.signIn.titleToken",
  "delete-organization": "web.account.signIn.titleDeleteOrganization",
  "leave-organization": "web.account.signIn.titleLeaveOrganization",
  "invite-people": "web.account.signIn.titleInvitePeople",
} as const satisfies Record<FreshSignInStep, string>;

function SignInNoticeText({
  refusal,
  onResend,
  resendFailed,
  resendForm,
  resendSentence,
}: {
  refusal: Exclude<SignInRefusal, ProviderRefusal>;
  onResend?: () => void;
  resendFailed?: boolean;
  resendForm?: string;
  resendSentence?: string;
}) {
  const t = useTranslations();
  switch (refusal.kind) {
    case "ended":
      if (refusal.passwordSave === "refused")
        return t("web.account.security.password.sessionEnded");
      if (refusal.passwordSave === "unconfirmed")
        return t("web.account.security.password.sessionEndedUnconfirmed");
      return t("web.account.signIn.ended");
    case "wrong-credentials":
      return t(
        refusal.login?.includes("@")
          ? "web.account.signIn.wrongCredentialsEmail"
          : "web.account.signIn.wrongCredentialsUsername",
      );
    case "unconfirmed-email":
      return (
        <>
          {t("web.account.signIn.unconfirmedEmail")}{" "}
          {(onResend || resendForm) && (
            <NoticeLink onClick={onResend} form={resendForm}>
              {t("web.account.signIn.sendItAgain")}
            </NoticeLink>
          )}
          {resendFailed && (
            <>
              {" "}
              <span>{resendSentence ?? t(validation.retry)}</span>
            </>
          )}
        </>
      );
    case "locked":
      return t("web.account.signIn.locked", {
        retryTime: refusal.retryTime,
      });
  }
}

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
        message: <SignInNoticeText refusal={refusal} />,
      };
    case "wrong-credentials":
      return { message: <SignInNoticeText refusal={refusal} /> };
    case "unconfirmed-email":
      return {
        tone: "warning",
        message: (
          <SignInNoticeText
            refusal={refusal}
            onResend={onResend}
            resendFailed={resendFailed}
            resendForm={resendForm}
            resendSentence={resendSentence}
          />
        ),
      };
    case "locked":
      return {
        tone: "warning",
        message: <SignInNoticeText refusal={refusal} />,
      };
    default:
      return providerRefusalNotice(refusal);
  }
}

export type SignInViewProps = {
  entry?: AccountEntry;
  /** A signed-out export download asked for this sign-in. */
  forExport?: "download";
  /** An action asked for a fresh sign-in. */
  fresh?: boolean;
  /** The step that asked for the fresh sign-in, where it is known. */
  step?: FreshSignInStep;
  /** The page the person came from, offered as Go back on a fresh sign-in. */
  backHref?: string;
  /** The browser's sign-in ended before arriving here. */
  ended?: boolean;
  providers: readonly AccountProvider[];
  newAccountNotice?: ReactNode;
  methods: AccountMethods;
  /** The account store takes no username with a password. */
  emailOnly?: boolean;
  /** A new object for each answer that refused the password. */
  refused?: object;
  initialDraft?: Partial<SignInDraft>;
  errors?: Partial<SignInDraft>;
  focusKey?: unknown;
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
  t: Translate,
  entry: AccountEntry | undefined,
  forExport: SignInViewProps["forExport"],
  fresh: boolean | undefined,
  step: FreshSignInStep | undefined,
  ended: boolean,
): string {
  if (fresh && step) return t(stepTitles[step]);
  if (forExport === "download")
    return t("web.account.signIn.titleExportDownload");
  if (fresh) return t("web.account.signIn.titleFresh");
  if (ended) return t("web.account.signIn.titleDefault", { brand: t("brand") });
  return entry?.returnTo
    ? t("web.account.signIn.titleReturnTo")
    : t("web.account.signIn.titleDefault", { brand: t("brand") });
}

export function SignInView({
  entry,
  forExport,
  fresh,
  step,
  backHref,
  ended = false,
  providers,
  newAccountNotice,
  methods,
  emailOnly,
  refused,
  initialDraft,
  errors,
  focusKey,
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
  const t = useTranslations();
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
  const credentialsRefusal = refusal?.kind === "wrong-credentials";
  const refusalNotice =
    refusal &&
    signInNotice(
      credentialsRefusal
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
      {t("web.account.signIn.forgotPassword")}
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
      loadingLabel={t("web.account.signIn.sendingLink")}
      disabled={cannotSubmit || (!controls && !onEmailLink)}
      onClick={controls ? undefined : () => onEmailLink?.(login, currentEntry)}
    >
      {t("web.account.signIn.emailLink")}
    </Button>
  );

  return (
    <AccountAuthPanel
      title={signInTitle(
        t,
        entry,
        forExport,
        fresh,
        step,
        ended || refusal?.kind === "ended",
      )}
      notice={
        credentialsRefusal
          ? refusalNotice
            ? notice
            : undefined
          : (refusalNotice ?? notice)
      }
      fieldAlert={credentialsRefusal ? refusalNotice : undefined}
      newAccountNotice={
        !fresh && providers.length ? newAccountNotice : undefined
      }
      noticeBeforeProviders={
        !offline && (refusal?.kind === "allowlist" || refusal?.kind === "ended")
      }
      errors={errors}
      focusKey={focusKey}
      offline={offline}
      busy={busy}
      challenge={challenge}
      submitLabel={
        methods.password
          ? t("web.account.signIn.submit")
          : t("web.account.signIn.emailLink")
      }
      submitIntent={methods.password ? "submit" : "email-link"}
      submitDisabled={!controls && !methods.password && !onEmailLink}
      controls={controls}
      formId={id}
      loadingLabel={
        methods.password
          ? t("web.account.signIn.loading")
          : t("web.account.signIn.sendingLink")
      }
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
        providers.length > 0 ? (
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
        ) : undefined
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
              {t("web.account.signIn.passkey")}
            </Button>
          )}
          {!methods.password && recovery}
        </>
      }
      footer={
        fresh ? (
          backHref && (
            <AccountLink href={backHref} disabled={busy !== undefined}>
              {t("web.account.signIn.goBack")}
            </AccountLink>
          )
        ) : !(signUpHref || onSignUp) ? undefined : (
          <span>
            {t.rich("web.account.signIn.newToBrand", {
              brand: t("brand"),
              link: (children) => (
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
                  {children}
                </AccountLink>
              ),
            })}
          </span>
        )
      }
    >
      <AccountTextField
        label={
          takesUsername
            ? t("web.account.signIn.loginLabel")
            : t("web.account.signIn.emailLabel")
        }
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
          label={t("web.account.signIn.passwordLabel")}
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
