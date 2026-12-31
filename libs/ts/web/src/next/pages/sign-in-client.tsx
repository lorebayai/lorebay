"use client";

import { useTranslations } from "#translator";
import { useId, useState } from "react";
import { refusalText } from "../../shell/action-result";
import {
  SignInView,
  type SignInRefusal,
  type SignInViewProps,
} from "../../views/account/accounts/sign-in/sign-in-view";
import type {
  AccountMethods,
  AccountProvider,
  AuthChallenge,
} from "../../views/account/accounts/sign-up/account-parts";
import { SignInConfirmationSentView } from "../../views/account/accounts/sign-up/email-link-view";
import type { AccountEntry } from "../../views/account/accounts/sign-up/entry-context";
import type { SignInResult } from "../actions/sign-in";
import {
  DocumentContinuation,
  HiddenFields,
  openAuthEntry,
  refusalNotice,
  refusedPassword,
  useEntryDraft,
  useFieldWords,
  usePressedAction,
} from "../auth/auth-forms";
import { BotCheck, type BotCheckConfig } from "../auth/bot-check";
import type { ChallengeDelivery } from "../auth/challenge-document";
import { useAuthSubmission } from "../auth/use-auth-submission";

function signInRefusal(
  code: string | undefined,
  callback: string | undefined,
  login: string | undefined,
  detail: string | undefined,
): SignInRefusal | undefined {
  switch (code ?? callback) {
    case "sign_in.failed":
      return { kind: "wrong-credentials", login };
    case "sign_in.email_unconfirmed":
      return { kind: "unconfirmed-email" };
    case "sign_up.provider_email_unverified":
      return { kind: "unverified-email", sentence: detail };
    case "sign_up.not_allowed":
      return { kind: "allowlist" };
    case "sign_in.not_finished":
      return { kind: "unfinished" };
    case "session.ended":
      return { kind: "ended" };
    case "password.not_saved":
      return { kind: "ended", passwordSave: "refused" };
    case "password.save_unconfirmed":
      return { kind: "ended", passwordSave: "unconfirmed" };
    default:
      return callback && !code ? { kind: "unfinished" } : undefined;
  }
}

export function SignInClient({
  action,
  entry,
  forExport,
  fresh,
  step,
  backHref,
  signInHref,
  methods,
  emailOnly,
  providers,
  newAccountNotice,
  notice,
  botCheck,
  delivery,
  signUpHref,
  recoveryHref,
}: {
  action: (
    previous: SignInResult | null,
    form: FormData,
  ) => Promise<SignInResult>;
  entry: AccountEntry;
  forExport?: SignInViewProps["forExport"];
  fresh?: boolean;
  step?: SignInViewProps["step"];
  backHref?: string;
  signInHref?: string;
  methods: AccountMethods;
  emailOnly: boolean;
  providers: readonly AccountProvider[];
  newAccountNotice?: SignInViewProps["newAccountNotice"];
  notice?: string;
  botCheck: BotCheckConfig | null;
  delivery?: ChallengeDelivery;
  signUpHref?: string;
  recoveryHref?: string;
}) {
  const t = useTranslations();
  const providerForm = useId();
  const resendForm = useId();
  const submission = useAuthSubmission(action);
  const { result, formAction, pending } = submission;
  const errors = useFieldWords(result?.fields);
  const { busy, onSubmit } = usePressedAction(submission);
  const [entryEmail, setEntryEmail] = useState<string>();
  const [challenge, setChallenge] = useState<AuthChallenge>();
  const [outdated, setOutdated] = useState<unknown>();
  useEntryDraft(result?.draft?.login, setEntryEmail);
  const value = result?.ok ? result.value : undefined;
  const code = result?.ok === false ? result.code : undefined;
  const login = result?.draft?.login;
  const detail = result?.ok === false ? refusalText(t, result) : undefined;
  const refusal = signInRefusal(code, notice, login, detail);
  const canResend =
    login?.includes("@") &&
    (value?.kind === "email_sent" ||
      refusal?.kind === "unconfirmed-email" ||
      result?.draft?.resendFrom);
  const receipt =
    value?.kind === "email_sent" || result?.draft?.resendFrom === "receipt";

  return (
    <>
      <DocumentContinuation
        href={value?.kind === "document" ? value.href : undefined}
      />
      {canResend && (
        <form id={resendForm} action={formAction} onSubmit={onSubmit} hidden>
          <HiddenFields
            values={
              result?.draft?.emailLink
                ? { intent: "resend_email_link", login }
                : { intent: "resend", email: login }
            }
          />
        </form>
      )}
      {receipt && login ? (
        <SignInConfirmationSentView
          email={login}
          signInHref={signInHref}
          resend={{
            form: resendForm,
            status: pending
              ? "sending"
              : result.draft?.resendFrom && result.ok
                ? "sent"
                : undefined,
            failed: !result.ok,
            onResend: () => {},
          }}
          notice={result.ok ? undefined : refusalNotice(result)}
        />
      ) : (
        <>
          <form
            id={providerForm}
            action={formAction}
            onSubmit={onSubmit}
            hidden
          >
            <HiddenFields values={{ intent: "oidc" }} />
          </form>
          <SignInView
            key={entryEmail}
            entry={{ ...entry, email: entryEmail }}
            forExport={forExport}
            fresh={fresh}
            step={step}
            backHref={backHref}
            ended={
              notice === "session.ended" || notice?.startsWith("password.")
            }
            initialDraft={{ login }}
            busy={busy}
            challenge={challenge}
            errors={errors}
            focusKey={result}
            refusal={
              refusal ??
              (result?.draft?.resendFrom === "sign_in"
                ? { kind: "unconfirmed-email" }
                : undefined)
            }
            resendFailed={
              result?.ok === false && result.draft?.resendFrom === "sign_in"
            }
            resendForm={canResend ? resendForm : undefined}
            resendSentence={detail}
            notice={
              code === "sign_in.failed"
                ? undefined
                : refusalNotice(result, outdated)
            }
            methods={methods}
            emailOnly={emailOnly}
            refused={refusedPassword(result)}
            providers={providers}
            newAccountNotice={newAccountNotice}
            controls={{ action: formAction, onSubmit }}
            providerForm={providerForm}
            challengeField={
              botCheck && (
                <BotCheck
                  config={botCheck}
                  delivery={delivery}
                  answer={result}
                  refused={code === "bot_check.failed"}
                  onChallenge={setChallenge}
                  onFail={setOutdated}
                />
              )
            }
            signUpHref={signUpHref}
            onSignUp={
              signUpHref
                ? (draft) => {
                    openAuthEntry(signUpHref, draft);
                  }
                : undefined
            }
            recoveryHref={recoveryHref}
            onForgotPassword={
              recoveryHref
                ? (draft) => {
                    openAuthEntry(recoveryHref, draft);
                  }
                : undefined
            }
            onSubmit={() => {}}
            onProvider={() => {}}
          />
        </>
      )}
    </>
  );
}
