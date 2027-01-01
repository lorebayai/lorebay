"use client";

import { Button } from "@lorebay/ui/button";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { Seal } from "@lorebay/ui/seal";
import { useTranslations } from "#translator";
import { Check } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import type { WebMessageKey } from "../../../../../messages";
import { EmailAddress } from "../../../../shell/dialog-parts";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  AccountLink,
  AccountPasswordField,
  NewAccountNotice,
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
import { validation } from "./account-validation";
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
  const t = useTranslations();
  const resendId = useId();
  const checking = isChecking(challenge);

  return (
    <AccountFocused
      align="center"
      title={title}
      trust={<Seal pose="email-sent" size="moment" />}
      description={children}
      actionLayout="stack"
      primaryAction={
        resend ? (
          resend.status === "sent" ? (
            <span className={styles.sent}>
              <Icon icon={Check} />
              {t("web.account.emailLink.sentAgain")}
            </span>
          ) : (
            <Button
              id={resendId}
              size="lg"
              variant="secondary"
              type={resend.form ? "submit" : "button"}
              form={resend.form}
              loading={resend.status === "sending"}
              loadingLabel={t("web.account.emailLink.sending")}
              disabled={resend.disabled || resend.status === "sending"}
              focusableWhenDisabled={checking}
              onClick={
                resend.form
                  ? undefined
                  : () => {
                      if (!holdForChallenge(challenge)) resend.onResend();
                    }
              }
            >
              {checking
                ? t("web.account.emailLink.checking")
                : t("web.account.emailLink.sendItAgain")}
            </Button>
          )
        ) : undefined
      }
      footer={
        before || after ? (
          <div className={styles.lines}>
            {before}
            {after}
          </div>
        ) : undefined
      }
      status={
        resend?.status === "sent"
          ? t("web.account.emailLink.sentAgain")
          : resend?.status === "sending"
            ? t("web.account.emailLink.sendingAgain")
            : undefined
      }
    >
      <AccountAlert
        notice={challengeNotice(challenge, {
          disabled: resend?.status === "sending",
          refusal:
            notice ??
            (resend?.failed ? { message: t(validation.retry) } : undefined),
          next: resendId,
        })}
      />
      {(challengeField || (resend && challenge)) && (
        <div className={styles.lines}>
          {challengeField}
          {resend && challenge && <ChallengeStatus challenge={challenge} />}
        </div>
      )}
    </AccountFocused>
  );
}

function ReceiptAddress({ email }: { email: string }) {
  const t = useTranslations();
  return (
    <FocusedPageLead
      lines={[
        t.rich("web.account.emailLink.sentTo", {
          address: () => (
            <strong className={styles.address}>
              <bdi>{email}</bdi>
            </strong>
          ),
        }),
        t("web.account.emailLink.openAnyDevice"),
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
  signInHref?: string;
  onSignIn?: () => void;
};

export function SignUpEmailSentView({
  email,
  onChangeEmail,
  changeEmailForm,
  resend,
  notice,
  providers = [],
  signInHref,
  onSignIn,
}: SignUpEmailSentViewProps) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <EmailSentView
      title={t("web.account.emailLink.checkYourEmail")}
      resend={resend}
      notice={notice}
      after={
        <>
          {(signInHref || onSignIn) && (
            <p>
              <AccountLink href={signInHref} onClick={onSignIn}>
                {t("web.account.forgotPassword.backToSignIn")}
              </AccountLink>
            </p>
          )}
          {providers.length > 0 && (
            <p>
              {t.rich("web.account.emailLink.tryProviders", {
                providers: () =>
                  format.list(
                    providers.map((name, index) => (
                      <bdi key={index}>{name}</bdi>
                    )),
                    "or",
                  ),
              })}
            </p>
          )}
        </>
      }
      before={
        (onChangeEmail || changeEmailForm) && (
          <p>
            {t.rich("web.account.emailLink.wrongAddress", {
              link: (children) => (
                <AccountLink onClick={onChangeEmail} form={changeEmailForm}>
                  {children}
                </AccountLink>
              ),
            })}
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
  signInHref?: string;
  onSignIn?: () => void;
} & Pick<
  EmailSentViewProps,
  "resend" | "challenge" | "challengeField" | "notice"
>;

export function SignInConfirmationSentView({
  email,
  signInHref,
  onSignIn,
  ...props
}: SignInConfirmationSentViewProps) {
  const t = useTranslations();
  return (
    <EmailSentView
      {...props}
      title={t("web.account.emailLink.checkYourEmail")}
      after={
        (signInHref || onSignIn) && (
          <p>
            <AccountLink href={signInHref} onClick={onSignIn}>
              {t("web.account.forgotPassword.backToSignIn")}
            </AccountLink>
          </p>
        )
      }
    >
      <ReceiptAddress email={email} />
    </EmailSentView>
  );
}

const confirmationKeys = {
  sign_up: {
    title: "web.account.emailLink.confirmSignUpTitle",
    lead: "web.account.emailLink.confirmSignUpLead",
  },
  sign_in: {
    title: "web.account.emailLink.confirmSignInTitle",
    lead: "web.account.emailLink.confirmSignInLead",
  },
  recovery: {
    title: "web.account.emailLink.confirmRecoveryTitle",
    lead: "web.account.emailLink.confirmRecoveryLead",
  },
  email_change: {
    title: "web.account.emailLink.confirmEmailChangeTitle",
    lead: "web.account.emailLink.confirmEmailChangeLead",
  },
} as const satisfies Record<
  string,
  { title: WebMessageKey; lead: WebMessageKey }
>;

type NewAccountDraft = { name: string; password: string };

export type ConfirmEmailLinkViewProps = {
  kind: keyof typeof confirmationKeys;
  /** Names the recovery link's account when known before confirming. */
  accountEmail?: string;
  /** Warns that confirming replaces another account's active browser session. */
  switchesBrowser?: boolean;
  /** Asks for the name and password of the account the link creates. */
  newAccount?: {
    email: string;
    notice?: ReactNode;
    rule?: string;
    /** Hides the rule hint when the password error already states the same rule. */
    ruleHidden?: boolean;
    /** The name kept across a refusal. */
    name?: string;
    errors?: Partial<NewAccountDraft>;
    focusKey?: unknown;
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
  accountEmail,
  switchesBrowser,
  newAccount,
  busy,
  offline,
  notice,
  onConfirm,
  controls,
  formAction,
}: ConfirmEmailLinkViewProps) {
  const t = useTranslations();
  const { title, lead } = confirmationKeys[kind];
  const formId = useId();
  const action = controls?.action ?? formAction;
  const [name, setName] = useState(newAccount?.name ?? "");
  const [password, setPassword] = useRefusablePassword("", newAccount?.refused);

  return (
    <AccountFocused
      align={newAccount ? undefined : "center"}
      title={t(title)}
      titleSize={kind === "recovery" ? "headline" : "section"}
      description={
        kind === "recovery" && !newAccount && accountEmail ? (
          <FocusedPageLead
            lines={[
              t.rich("web.account.newPassword.forAccount", {
                address: () => <EmailAddress address={accountEmail} />,
              }),
              t(lead),
              ...(switchesBrowser
                ? [t("web.account.emailLink.confirmRecoverySwitchesBrowser")]
                : []),
            ]}
          />
        ) : (
          <FocusedPageLead>
            {newAccount
              ? t.rich("web.account.emailLink.confirmNewAccountLead", {
                  address: () => <EmailAddress address={newAccount.email} />,
                })
              : t(lead)}
          </FocusedPageLead>
        )
      }
      actionLayout="stack"
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          loading={busy}
          disabled={offline}
          loadingLabel={t("web.account.emailLink.confirmLoading")}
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
          {t("web.account.emailLink.confirm")}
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
          focusKey={newAccount.focusKey}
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
            label={t("web.account.emailLink.nameLabel")}
            name="name"
            autoComplete="name"
            value={name}
            onChange={setName}
            error={newAccount.errors?.name}
            readOnly={busy}
          />
          <AccountPasswordField
            label={t("web.account.emailLink.passwordLabel")}
            autoComplete="new-password"
            value={password}
            onChange={setPassword}
            error={newAccount.errors?.password}
            hint={newAccount.rule}
            hintHidden={newAccount.ruleHidden}
            readOnly={busy}
          />
        </AccountForm>
      )}
      <NewAccountNotice>{newAccount?.notice}</NewAccountNotice>
    </AccountFocused>
  );
}

export type EmailChangeConfirmedViewProps = {
  confirmBoth?: boolean;
  continueHref?: string;
  /** Chooses "Profile" when signed in, and "Sign in" otherwise. */
  signedIn?: boolean;
};

export function EmailChangeConfirmedView({
  confirmBoth,
  continueHref,
  signedIn,
}: EmailChangeConfirmedViewProps = {}) {
  const t = useTranslations();
  return (
    <AccountFocused
      align="center"
      title={t(
        confirmBoth
          ? "web.account.emailLink.confirmEmailChangeTitle"
          : "web.account.emailLink.emailConfirmedTitle",
      )}
      titleSize="section"
      description={
        <FocusedPageLead>
          {t(
            confirmBoth
              ? "web.account.emailLink.confirmOtherAddress"
              : "web.account.emailLink.newEmailSaved",
          )}
        </FocusedPageLead>
      }
      footer={
        continueHref ? (
          <div
            className={[styles.lines, styles.confirmedLink]
              .filter(Boolean)
              .join(" ")}
          >
            <p>
              <AccountLink href={continueHref}>
                {t(
                  signedIn
                    ? "web.account.emailLink.profile"
                    : "web.account.emailLink.signIn",
                )}
              </AccountLink>
            </p>
          </div>
        ) : undefined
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
  /** What became of a save the dead link refused. */
  save?: "not_saved" | "unconfirmed";
};

export function ExpiredEmailLinkView({
  onSendNewLink,
  href,
  newerEmail,
  setupLink,
  continueHref,
  signInHref,
  save,
}: ExpiredEmailLinkViewProps) {
  const t = useTranslations();
  const unconfirmed = save === "unconfirmed";
  const lines = [
    unconfirmed && t("web.account.newPassword.endedUnconfirmed"),
    unconfirmed && newerEmail
      ? t("web.account.emailLink.onceOrNewerEmail")
      : t("web.account.emailLink.expiredLead"),
    !unconfirmed && newerEmail && t("web.account.emailLink.newerEmail"),
    setupLink && t("web.account.emailLink.setupLinkAgain"),
    save === "not_saved" && t("web.account.newPassword.notSaved"),
  ].filter(Boolean) as string[];
  const [label, target] = continueHref
    ? [t("web.account.emailLink.continue"), continueHref]
    : href || onSendNewLink
      ? [t("web.account.emailLink.sendNewLink"), href]
      : [t("web.account.emailLink.signIn"), signInHref];
  const secondarySignIn =
    !continueHref && (href || onSendNewLink) && signInHref;
  return (
    <AccountFocused
      align="center"
      trust={<Seal pose="not-found" size="moment" />}
      title={t("web.account.emailLink.expiredTitle")}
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
      secondaryAction={
        secondarySignIn && (
          <AccountLink href={secondarySignIn}>
            {t("web.account.forgotPassword.backToSignIn")}
          </AccountLink>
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
  const t = useTranslations();
  const lines = [
    sentence,
    passwordUnsaved &&
      t(
        forgotPasswordHref
          ? "web.account.emailLink.chooseForgotPassword"
          : "web.account.emailLink.trySignInPassword",
      ),
  ].filter(Boolean) as string[];
  const href = forgotPasswordHref ?? signInHref;
  return (
    <AccountFocused
      align="center"
      trust={<Seal pose="not-found" size="moment" />}
      title={t("web.account.emailLink.unfinishedTitle")}
      titleSize="section"
      description={
        lines.length > 0 ? <FocusedPageLead lines={lines} /> : undefined
      }
      actionLayout="stack"
      primaryAction={
        href && (
          <Button size="lg" variant="primary" render={<a href={href} />}>
            {t(
              forgotPasswordHref
                ? "web.account.emailLink.forgotPassword"
                : "web.account.emailLink.signIn",
            )}
          </Button>
        )
      }
    />
  );
}
