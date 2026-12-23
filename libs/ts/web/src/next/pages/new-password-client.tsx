"use client";

import {
  SetupLinkView,
  type SetupLinkRefusal,
} from "../../views/account/accounts/setup-link/setup-link-view";
import { NewPasswordView } from "../../views/account/accounts/sign-in/new-password-view";
import type { AuthFlow, AuthForm } from "../auth/auth-action";
import { DocumentContinuation, refusalNotice } from "../auth/auth-forms";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";

export const endedSetupLink =
  "This setup link was used or has expired. Ask for a new one.";

export function NewPasswordClient({
  action,
  passwordRule,
  signInHref,
}: {
  action: AuthForm<AuthFlow>;
  passwordRule?: string;
  signInHref?: string;
}) {
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action, {
    stripCode: true,
  });
  if (result?.ok === false && result.code === "setup_link.ended")
    return (
      <SetupLinkRefused
        state="ended"
        sentence={result.detail ?? endedSetupLink}
        signInHref={signInHref}
      />
    );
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

export function SetupLinkRefused({
  signInHref,
  ...refusal
}: SetupLinkRefusal & { signInHref?: string }) {
  useStripCode();
  return <SetupLinkView {...refusal} signInHref={signInHref} />;
}
