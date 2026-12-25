"use client";

import { FocusedPageLead } from "@lorebay/ui/focused-page";

import type { ConfirmationKind } from "../../server/auth";
import { AccountFocused } from "../../views/account/accounts/sign-up/account-parts";
import {
  ConfirmEmailLinkView,
  ExpiredEmailLinkView,
  SignUpUnfinishedView,
} from "../../views/account/accounts/sign-up/email-link-view";
import type { ConfirmResult } from "../actions/auth-confirm";
import {
  DocumentContinuation,
  DownloadStarted,
  refusalNotice,
  refusedPassword,
} from "../auth/auth-forms";
import { deadLink } from "../auth/recovery-refusals";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";

export function InvalidAuthLink() {
  useStripCode();
  return (
    <AccountFocused
      title="This link is invalid"
      titleSize="section"
      description={
        <FocusedPageLead>
          Open the link from your email to continue.
        </FocusedPageLead>
      }
    />
  );
}

type NewAccount = {
  email: string;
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
  newAccount,
}: {
  action: (
    previous: ConfirmResult | null,
    form: FormData,
  ) => Promise<ConfirmResult>;
  kind: ConfirmationKind;
  newLinkHref?: string;
  /** Present for a hosted sign-up's link alone. */
  newAccount?: NewAccount;
}) {
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action, {
    stripCode: true,
  });
  const value = result?.ok ? result.value : undefined;
  const refusal = result?.ok === false ? result : undefined;
  if (refusal?.code === "link.invalid") return <InvalidAuthLink />;
  if (refusal && deadLink.has(refusal.code))
    return (
      <DeadLink
        href={newLinkHref}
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
        sentence={refusal.detail}
        passwordUnsaved={unsaved}
        forgotPasswordHref={unsaved ? newAccount.forgotPasswordHref : undefined}
        signInHref={newAccount.signInHref}
      />
    );
  }
  if (value?.kind === "download")
    return (
      <DownloadStarted href={value.href} continueHref={value.continueHref} />
    );
  return (
    <>
      <DocumentContinuation
        href={value?.kind === "document" ? value.href : undefined}
      />
      <ConfirmEmailLinkView
        kind={kind}
        newAccount={
          newAccount && {
            email: newAccount.email,
            rule: newAccount.rule,
            name: refusal?.draft?.name,
            errors: fields,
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
  href,
  newAccount,
  signedIn,
}: {
  href?: string;
  newAccount?: NewAccount;
  signedIn?: boolean;
}) {
  if (!newAccount) return <ExpiredEmailLinkView href={href} />;
  if (signedIn)
    return (
      <ExpiredEmailLinkView newerEmail continueHref={newAccount.continueHref} />
    );
  return (
    <ExpiredEmailLinkView
      newerEmail
      href={href}
      signInHref={href ? undefined : newAccount.signInHref}
      setupLink={!href && newAccount.inviteOnly}
    />
  );
}
