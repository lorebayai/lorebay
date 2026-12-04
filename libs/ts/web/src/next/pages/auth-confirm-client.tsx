"use client";

import { FocusedPageLead } from "@lorebay/ui/focused-page";

import type { ConfirmationKind } from "../../server/auth";
import { AccountFocused } from "../../views/account/accounts/sign-up/account-parts";
import {
  ConfirmEmailLinkView,
  ExpiredEmailLinkView,
} from "../../views/account/accounts/sign-up/email-link-view";
import type { AuthFlow, AuthForm } from "../auth/auth-action";
import { DocumentContinuation, refusalNotice } from "../auth/auth-forms";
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

export function AuthConfirmClient({
  action,
  kind,
  newLinkHref,
}: {
  action: AuthForm<AuthFlow>;
  kind: ConfirmationKind;
  newLinkHref: string;
}) {
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action, {
    stripCode: true,
  });
  const value = result?.ok ? result.value : undefined;
  if (
    result?.ok === false &&
    (result.code === "not_found.generic" || result.code === "sign_in.failed")
  )
    return <ExpiredEmailLinkView href={newLinkHref} onSendNewLink={() => {}} />;
  return (
    <>
      <DocumentContinuation
        href={value?.kind === "document" ? value.href : undefined}
      />
      <ConfirmEmailLinkView
        kind={kind}
        busy={pending}
        notice={refusalNotice(result)}
        controls={{ action: formAction, onSubmit }}
        onConfirm={() => {}}
      />
    </>
  );
}
