"use client";

import { FocusedPageLead } from "@lorebay/ui/focused-page";

import { NewPasswordView } from "../../views/account/accounts/sign-in/new-password-view";
import { AccountFocused } from "../../views/account/accounts/sign-up/account-parts";
import type { AuthFlow, AuthForm } from "../auth/auth-action";
import { DocumentContinuation, refusalNotice } from "../auth/auth-forms";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";

export const endedSetupLink =
  "This setup link was used or has expired. Ask for a new one.";

export function NewPasswordClient({
  action,
  passwordRule,
}: {
  action: AuthForm<AuthFlow>;
  passwordRule?: string;
}) {
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action, {
    stripCode: true,
  });
  if (result?.ok === false && result.code === "setup_link.ended")
    return <SetupLinkEnded sentence={result.detail ?? endedSetupLink} />;
  return (
    <>
      <DocumentContinuation
        href={
          result?.ok && result.value.kind === "document"
            ? result.value.href
            : undefined
        }
      />
      <NewPasswordView
        passwordRule={passwordRule}
        error={result?.fields?.password}
        notice={refusalNotice(result)}
        busy={pending}
        controls={{ action: formAction, onSubmit }}
        onSubmit={() => {}}
      />
    </>
  );
}

export function SetupLinkEnded({
  sentence = endedSetupLink,
}: {
  sentence?: string;
}) {
  useStripCode();
  return (
    <AccountFocused
      title="This setup link has ended"
      titleSize="section"
      description={<FocusedPageLead>{sentence}</FocusedPageLead>}
    />
  );
}
