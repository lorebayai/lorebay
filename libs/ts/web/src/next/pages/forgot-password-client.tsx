"use client";

import { useId, useState } from "react";
import {
  ForgotPasswordView,
  RecoveryEmailSentView,
} from "../../views/account/accounts/sign-in/forgot-password-view";
import {
  holdForChallenge,
  type AuthChallenge,
} from "../../views/account/accounts/sign-up/account-parts";
import type { AccountEntry } from "../../views/account/accounts/sign-up/entry-context";
import type { RecoveryResult } from "../actions/forgot-password";
import {
  DocumentContinuation,
  HiddenFields,
  openAuthEntry,
  refusalNotice,
  refusalOutdated,
  useEntryDraft,
} from "../auth/auth-forms";
import { BotCheck, type BotCheckConfig } from "../auth/bot-check";
import type { ChallengeDelivery } from "../auth/challenge-document";
import { useAuthSubmission } from "../auth/use-auth-submission";

export function ForgotPasswordClient({
  action,
  entry,
  hosted,
  signInHref,
  botCheck,
  delivery,
}: {
  action: (
    previous: RecoveryResult | null,
    form: FormData,
  ) => Promise<RecoveryResult>;
  entry: AccountEntry;
  hosted: boolean;
  signInHref?: string;
  botCheck: BotCheckConfig | null;
  delivery?: ChallengeDelivery;
}) {
  const resendForm = useId();
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
  const value = result?.ok ? result.value : undefined;
  const [entryEmail, setEntryEmail] = useState<string>();
  const email = result?.draft?.email;
  useEntryDraft(email, setEntryEmail);
  const [challenge, setChallenge] = useState<AuthChallenge>();
  const [outdated, setOutdated] = useState<unknown>();
  const challengeField = botCheck && (
    <BotCheck
      config={botCheck}
      delivery={delivery}
      answer={result}
      onChallenge={setChallenge}
      onFail={setOutdated}
    />
  );

  return (
    <>
      <DocumentContinuation
        href={value?.kind === "document" ? value.href : undefined}
      />
      {result?.receipt ? (
        <>
          <form
            id={resendForm}
            action={formAction}
            onSubmit={(event) => {
              if (holdForChallenge(challenge)) event.preventDefault();
              else onSubmit(event);
            }}
          >
            <HiddenFields values={{ email }} />
            {email && result.resend !== "sent" && challengeField}
          </form>
          <RecoveryEmailSentView
            challenge={challenge}
            notice={
              !result.ok && result.code === "bot_check.failed"
                ? refusalNotice(result, outdated)
                : undefined
            }
            signInHref={signInHref}
            onSignIn={
              signInHref
                ? () => {
                    openAuthEntry(signInHref, { ...entry, email });
                  }
                : undefined
            }
            resend={
              email
                ? {
                    onResend: () => {},
                    form: resendForm,
                    status: pending
                      ? "sending"
                      : result.resend === "sent"
                        ? "sent"
                        : undefined,
                    failed:
                      result.resend === "failed" &&
                      !refusalOutdated(result, outdated),
                  }
                : undefined
            }
          />
        </>
      ) : (
        <ForgotPasswordView
          key={entryEmail}
          entry={{ ...entry, email: email ?? entryEmail }}
          error={result?.fields?.email}
          busy={pending}
          notice={refusalNotice(result, outdated)}
          signInHref={signInHref}
          onSignIn={
            signInHref
              ? (draft) => {
                  openAuthEntry(signInHref, draft);
                }
              : undefined
          }
          onSubmit={() => {}}
          onHostedStart={hosted ? () => {} : undefined}
          controls={{ action: formAction, onSubmit }}
          challenge={challenge}
          challengeField={challengeField}
        />
      )}
    </>
  );
}
