"use client";

import { useRef, useState } from "react";
import { useTranslations } from "#translator";

import { newIdempotencyKey } from "../../shell/action-result";
import {
  SetupLinkView,
  type SetupLinkRefusal,
} from "../../views/account/accounts/setup-link/setup-link-view";
import {
  NewPasswordView,
  PasswordSavedView,
} from "../../views/account/accounts/sign-in/new-password-view";
import { ExpiredEmailLinkView } from "../../views/account/accounts/sign-up/email-link-view";
import type { AuthFlow, AuthForm } from "../auth/auth-action";
import { DocumentContinuation, refusalNotice } from "../auth/auth-forms";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";

export const endedSetupLink =
  "This setup link was used or has expired. Ask for a new one.";

const endedRecovery = new Set([
  "session.fresh_sign_in_required",
  "session.provider_sign_in_required",
]);

export function NewPasswordClient({
  action,
  passwordRule,
  signInHref,
  recovery,
}: {
  action: AuthForm<AuthFlow>;
  passwordRule?: string;
  signInHref?: string;
  /** A recovery asks twice and ends on this page; a setup link does neither. */
  recovery?: {
    initialKey: string;
    forgotPasswordHref: string;
    inboxHref: string;
  };
}) {
  const t = useTranslations();
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action, {
    stripCode: true,
  });
  const [key, setKey] = useState(recovery?.initialKey);
  const sent = useRef(false);
  if (result?.ok === false && result.code === "setup_link.ended")
    return (
      <SetupLinkRefused
        state="ended"
        sentence={result.detail ?? endedSetupLink}
        signInHref={signInHref}
      />
    );
  if (recovery && result?.ok && result.value.kind === "password_saved")
    return (
      <PasswordSavedView
        action={{
          label: t("web.account.newPassword.inbox"),
          href: recovery.inboxHref,
          onOpen: () => {},
        }}
      />
    );
  if (recovery && result?.ok === false && endedRecovery.has(result.code))
    return <ExpiredEmailLinkView href={recovery.forgotPasswordHref} />;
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
        confirm={recovery && { error: result?.fields?.confirm }}
        notice={refusalNotice(result)}
        busy={pending}
        controls={{
          action: formAction,
          onSubmit: (event) => {
            onSubmit(event);
            sent.current ||= !event.defaultPrevented;
          },
          hidden: recovery && <input type="hidden" name="key" value={key} />,
        }}
        onEdit={() => {
          // The same key may only repeat the same form.
          if (!sent.current) return;
          sent.current = false;
          setKey(newIdempotencyKey());
        }}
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
