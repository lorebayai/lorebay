"use client";

import { isRedirectError } from "next/dist/client/components/redirect-error";
import { useRef, type ReactElement } from "react";
import { useTranslations } from "#translator";

import { announceSignOut, signOutTarget } from "../../shell/sign-out-signal";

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
  refusedPassword,
  useFieldWords,
  useHydrated,
} from "../auth/auth-forms";
import { deadLink, endedRecovery } from "../auth/recovery-refusals";
import { submissionKey } from "../auth/setup-link-submission";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";
import { InvalidAuthLink } from "./auth-confirm-client";
import { networkResult } from "./network-result";
import { StandaloneNoticeClient } from "./standalone-notice-client";

/** Kept for story fixtures only; pages word this from the catalog. */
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
  signedIn,
}: {
  action: NewPassword;
  passwordRule?: string;
  signInHref?: string;
  signedIn?: { reader: string; returnPath: string };
  /** A recovery asks twice and ends on this page; a setup link does neither. */
  recovery?: {
    forgotPasswordHref: string;
    /** A newer mail may hold a link that works. */
    newerEmail?: boolean;
    webBase: string;
    /** True when the action replaces or clears the sign-in before redirecting. */
    replacesSession?: boolean;
    expired?: boolean;
  };
}) {
  const t = useTranslations();
  const hydrated = useHydrated();
  const basePath = recovery
    ? signOutTarget(recovery.webBase).basePath
    : undefined;
  const edited = useRef(false);
  const sent = useRef<{ passwords: string; key: string }>(undefined);

  async function submitRecovery(
    previous: NewPasswordResult | null,
    form: FormData,
  ): Promise<NewPasswordResult> {
    // A refill can fire no input event, and a kept key may be an older password's.
    const passwords = JSON.stringify([
      form.get("password"),
      form.get("confirm"),
    ]);
    const repeats =
      previous?.key && !edited.current && sent.current?.passwords === passwords;
    const key = submissionKey(form, repeats ? sent.current?.key : undefined);
    sent.current = { passwords, key };
    edited.current = false;
    form.set("idempotencyKey", key);
    const response = await networkResult(async () => {
      try {
        const value = await action(previous, form);
        if (value.sessionEnded && basePath !== undefined)
          announceSignOut(basePath);
        return { ok: true as const, value };
      } catch (error) {
        if (
          recovery?.replacesSession &&
          isRedirectError(error) &&
          basePath !== undefined
        )
          announceSignOut(basePath);
        throw error;
      }
    });
    return response.ok
      ? response.value
      : {
          ...response,
          detail: undefined,
          messageKey: "web.account.newPassword.unconfirmed",
          key,
        };
  }

  // Without scripts, nothing can tell a changed password, so each send takes a new key.
  const { result, formAction, pending, onSubmit } = useAuthSubmission(
    hydrated && recovery ? submitRecovery : action,
    { stripCode: true },
  );
  const errors = useFieldWords(result?.fields, passwordRule);
  const guard = (view: ReactElement) =>
    signedIn && recovery ? (
      <StandaloneNoticeClient
        {...signedIn}
        webBase={recovery.webBase}
        awaitingAction={pending}
      >
        {view}
      </StandaloneNoticeClient>
    ) : (
      view
    );
  if (result?.ok === false && result.code === "setup_link.ended")
    return (
      <SetupLinkRefused
        state="ended"
        sentence={result.detail ?? t("web.account.setupLink.endedSentence")}
        signInHref={signInHref}
      />
    );
  if (recovery && result?.ok && result.value.kind === "password_saved")
    return guard(
      <PasswordSavedView
        action={{
          label: t("web.account.newPassword.continue"),
          href: result.value.continueHref,
          onOpen: () => {},
        }}
      />,
    );
  if (recovery && result?.ok === false) {
    if (result.code === "link.invalid") return guard(<InvalidAuthLink />);
    if (endedRecovery.has(result.code) || deadLink.has(result.code))
      return guard(
        <ExpiredEmailLinkView
          href={recovery.forgotPasswordHref}
          newerEmail={recovery.newerEmail}
          detail={t(
            result.outcomeUnconfirmed
              ? "web.account.newPassword.endedUnconfirmed"
              : "web.account.newPassword.notSaved",
          )}
        />,
      );
  }
  if (recovery?.expired && !pending)
    return guard(
      <ExpiredEmailLinkView
        href={recovery.forgotPasswordHref}
        newerEmail={recovery.newerEmail}
        detail={
          result?.key
            ? t("web.account.newPassword.endedUnconfirmed")
            : undefined
        }
      />,
    );
  return guard(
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
        passwordHintHidden={Boolean(result?.fields?.password?.isRule)}
        error={errors?.password}
        focusKey={result}
        confirm={recovery && { error: errors?.confirm }}
        refused={refusedPassword(result)}
        notice={refusalNotice(result)}
        busy={pending}
        controls={{ action: formAction, onSubmit }}
        onEdit={() => {
          edited.current = true;
        }}
        onSubmit={() => {}}
      />
    </>,
  );
}

export function SetupLinkRefused({
  signInHref,
  ...refusal
}: SetupLinkRefusal & { signInHref?: string }) {
  useStripCode();
  return <SetupLinkView {...refusal} signInHref={signInHref} />;
}
