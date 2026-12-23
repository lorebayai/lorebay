"use client";

import { useRef } from "react";
import { useTranslations } from "#translator";

import {
  SetupLinkView,
  type SetupLinkRefusal,
} from "../../views/account/accounts/setup-link/setup-link-view";
import {
  NewPasswordView,
  PasswordSavedView,
} from "../../views/account/accounts/sign-in/new-password-view";
import { ExpiredEmailLinkView } from "../../views/account/accounts/sign-up/email-link-view";
import type { NewPasswordResult } from "../actions/new-password";
import {
  DocumentContinuation,
  refusalNotice,
  useHydrated,
} from "../auth/auth-forms";
import { endedRecovery } from "../auth/recovery-refusals";
import { submissionKey } from "../auth/setup-link-submission";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";
import { networkResult } from "./network-result";

export const endedSetupLink =
  "This setup link was used or has expired. Ask for a new one.";

type NewPassword = (
  previous: NewPasswordResult | null,
  form: FormData,
) => Promise<NewPasswordResult>;

export function NewPasswordClient({
  action,
  passwordRule,
  signInHref,
  recovery,
}: {
  action: NewPassword;
  passwordRule?: string;
  signInHref?: string;
  /** A recovery asks twice and ends on this page; a setup link does neither. */
  recovery?: {
    forgotPasswordHref: string;
    startHref: string;
  };
}) {
  const t = useTranslations();
  const hydrated = useHydrated();
  const edited = useRef(false);

  async function submitRecovery(
    previous: NewPasswordResult | null,
    form: FormData,
  ): Promise<NewPasswordResult> {
    // The same key may only repeat the same form.
    const key = submissionKey(form, edited.current ? undefined : previous?.key);
    edited.current = false;
    form.set("idempotencyKey", key);
    const response = await networkResult(async () => ({
      ok: true as const,
      value: await action(previous, form),
    }));
    return response.ok
      ? response.value
      : {
          ...response,
          detail: t("web.account.newPassword.unconfirmed"),
          key,
        };
  }

  // Without scripts, the key travels in the action's own state.
  const { result, formAction, pending, onSubmit } = useAuthSubmission(
    hydrated && recovery ? submitRecovery : action,
    { stripCode: true },
  );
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
          label: t("web.account.newPassword.continue"),
          href: recovery.startHref,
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
        controls={{ action: formAction, onSubmit }}
        onEdit={() => {
          edited.current = true;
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
