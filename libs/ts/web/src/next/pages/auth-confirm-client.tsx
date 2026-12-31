"use client";

import { Button } from "@lorebay/ui/button";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { Seal } from "@lorebay/ui/seal";
import { useTranslations } from "#translator";
import type { ReactNode } from "react";

import type { ConfirmationKind } from "../../server/auth";
import { refusalText } from "../../shell/action-result";
import { AccountFocused } from "../../views/account/accounts/sign-up/account-parts";
import {
  ConfirmEmailLinkView,
  EmailChangeConfirmedView,
  ExpiredEmailLinkView,
  SignUpUnfinishedView,
} from "../../views/account/accounts/sign-up/email-link-view";
import type { ConfirmResult } from "../actions/auth-confirm";
import {
  DocumentContinuation,
  refusalNotice,
  refusedPassword,
  useFieldWords,
} from "../auth/auth-forms";
import { deadLink } from "../auth/recovery-refusals";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";

export function InvalidAuthLink({
  href,
  sendNewLink,
}: { href?: string; sendNewLink?: boolean } = {}) {
  const t = useTranslations();
  useStripCode();
  return (
    <AccountFocused
      align="center"
      trust={<Seal pose="not-found" size="moment" />}
      title={t("web.account.emailLink.invalidTitle")}
      titleSize="section"
      description={
        <FocusedPageLead>
          {t(
            sendNewLink
              ? "web.account.emailLink.invalidNewLinkDescription"
              : "web.account.emailLink.invalidDescription",
          )}
        </FocusedPageLead>
      }
      actionLayout="stack"
      primaryAction={
        href && (
          <Button size="lg" variant="primary" render={<a href={href} />}>
            {t(
              sendNewLink
                ? "web.account.emailLink.sendNewLink"
                : "web.account.emailLink.signIn",
            )}
          </Button>
        )
      }
    />
  );
}

export function EndedAuthLink({
  href,
  newerEmail,
  signInHref,
}: {
  href?: string;
  newerEmail?: boolean;
  signInHref?: string;
}) {
  useStripCode();
  return (
    <ExpiredEmailLinkView
      href={href}
      newerEmail={newerEmail}
      signInHref={signInHref}
    />
  );
}

type NewAccount = {
  email: string;
  notice?: ReactNode;
  rule?: string;
  continueHref: string;
  signInHref?: string;
  forgotPasswordHref?: string;
  inviteOnly: boolean;
};

export function AuthConfirmClient({
  action,
  kind,
  newLinkHref,
  signInHref,
  profileHref,
  accountEmail,
  switchesBrowser,
  newAccount,
}: {
  action: (
    previous: ConfirmResult | null,
    form: FormData,
  ) => Promise<ConfirmResult>;
  kind: ConfirmationKind;
  newLinkHref?: string;
  signInHref?: string;
  profileHref?: string;
  accountEmail?: string;
  switchesBrowser?: boolean;
  /** Present for a hosted sign-up's link alone. */
  newAccount?: NewAccount;
}) {
  const t = useTranslations();
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action, {
    stripCode: true,
  });
  const value = result?.ok ? result.value : undefined;
  const refusal = result?.ok === false ? result : undefined;
  const errors = useFieldWords(refusal?.fields, newAccount?.rule);
  const signedIn = Boolean(result?.signedIn);
  const emailChangeHref = signedIn ? profileHref : signInHref;
  if (value?.kind === "email_confirmed")
    return (
      <EmailChangeConfirmedView
        confirmBoth={value.otherAddressPending}
        continueHref={emailChangeHref}
        signedIn={signedIn}
      />
    );
  if (refusal?.code === "link.invalid")
    return (
      <InvalidAuthLink
        href={newLinkHref ?? newAccount?.signInHref}
        sendNewLink={
          Boolean(newLinkHref) && (kind === "recovery" || Boolean(newAccount))
        }
      />
    );
  if (refusal && deadLink.has(refusal.code))
    return (
      <DeadLink
        kind={kind}
        href={newLinkHref}
        signInHref={signInHref}
        continueHref={emailChangeHref}
        newAccount={newAccount}
        signedIn={refusal.signedIn}
      />
    );
  const fields = refusal?.fields;
  if (
    newAccount &&
    refusal &&
    refusal.code !== "unavailable" &&
    !fields?.name &&
    !fields?.password
  ) {
    const unsaved = refusal.code === "sign_up.password_unsaved";
    return (
      <SignUpUnfinishedView
        sentence={refusalText(t, refusal)}
        passwordUnsaved={unsaved}
        forgotPasswordHref={unsaved ? newAccount.forgotPasswordHref : undefined}
        signInHref={newAccount.signInHref}
      />
    );
  }
  return (
    <>
      <DocumentContinuation
        href={value?.kind === "document" ? value.href : undefined}
      />
      <ConfirmEmailLinkView
        kind={kind}
        accountEmail={accountEmail}
        switchesBrowser={switchesBrowser}
        newAccount={
          newAccount && {
            email: newAccount.email,
            notice: newAccount.notice,
            rule: newAccount.rule,
            ruleHidden: Boolean(fields?.password?.isRule),
            name: refusal?.draft?.name,
            errors,
            focusKey: result,
            refused: refusedPassword(result),
          }
        }
        busy={pending}
        notice={refusalNotice(result)}
        controls={{ action: formAction, onSubmit }}
        onConfirm={() => {}}
      />
    </>
  );
}

function DeadLink({
  kind,
  href,
  signInHref,
  continueHref,
  newAccount,
  signedIn,
}: {
  kind: ConfirmationKind;
  href?: string;
  signInHref?: string;
  continueHref?: string;
  newAccount?: NewAccount;
  signedIn?: boolean;
}) {
  if (kind === "email_change")
    return <ExpiredEmailLinkView continueHref={continueHref} />;
  if (!newAccount)
    return (
      <ExpiredEmailLinkView
        href={href}
        signInHref={signedIn ? undefined : signInHref}
      />
    );
  if (signedIn)
    return (
      <ExpiredEmailLinkView newerEmail continueHref={newAccount.continueHref} />
    );
  return (
    <ExpiredEmailLinkView
      newerEmail
      href={href}
      signInHref={newAccount.signInHref}
      setupLink={!href && newAccount.inviteOnly}
    />
  );
}
