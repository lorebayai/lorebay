"use client";

import { useId, useState, type SubmitEvent } from "react";
import {
  holdForChallenge,
  type AuthChallenge,
} from "../../views/account/accounts/sign-up/account-parts";
import {
  SignInConfirmationSentView,
  SignUpEmailSentView,
} from "../../views/account/accounts/sign-up/email-link-view";
import {
  SignUpView,
  type SignUpViewProps,
} from "../../views/account/accounts/sign-up/sign-up-view";
import type { SignUpResult } from "../actions/sign-up";
import {
  DocumentContinuation,
  HiddenFields,
  openAuthEntry,
  refusalNotice,
  refusedPassword,
  refusalOutdated,
  useEntryDraft,
  useFieldWords,
  usePressedAction,
} from "../auth/auth-forms";
import { BotCheck, type BotCheckConfig } from "../auth/bot-check";
import type { ChallengeDelivery } from "../auth/challenge-document";
import { useAuthSubmission } from "../auth/use-auth-submission";

type Props = Pick<
  SignUpViewProps,
  | "entry"
  | "signUp"
  | "setupLink"
  | "providers"
  | "methods"
  | "signInHref"
  | "signUpNotice"
  | "newAccountNotice"
  | "passwordRule"
> & {
  action: (
    previous: SignUpResult | null,
    form: FormData,
  ) => Promise<SignUpResult>;
  hosted: boolean;
  botCheck: BotCheckConfig | null;
  delivery?: ChallengeDelivery;
};

export function SignUpClient({
  action,
  hosted,
  botCheck,
  delivery,
  ...props
}: Props) {
  const providerForm = useId();
  const resendForm = useId();
  const changeEmailForm = useId();
  const submission = useAuthSubmission(action, {
    stripCode: props.setupLink !== undefined,
  });
  const { result, formAction, pending } = submission;
  const errors = useFieldWords(result?.fields);
  const { busy, onSubmit } = usePressedAction(submission);
  const [entryEmail, setEntryEmail] = useState<string>();
  const [challenge, setChallenge] = useState<AuthChallenge>();
  const [outdated, setOutdated] = useState<unknown>();
  const [changingEmail, setChangingEmail] = useState(false);
  const email = result?.draft?.email;
  useEntryDraft(email, setEntryEmail);
  const value = result?.ok ? result.value : undefined;
  const { signInHref } = props;
  const suggestion = result?.ok === false ? result.suggestion : undefined;
  const controls = { action: formAction, onSubmit };
  const refused = result?.ok === false && result.code === "bot_check.failed";
  const challengeField = botCheck && (
    <BotCheck
      config={botCheck}
      delivery={delivery}
      answer={result}
      refused={refused}
      forms={[providerForm, resendForm]}
      onChallenge={setChallenge}
      onFail={setOutdated}
    />
  );
  function onCheckedSubmit(event: SubmitEvent<HTMLFormElement>) {
    if (holdForChallenge(challenge, event)) event.preventDefault();
    else onSubmit(event);
  }
  const resend = {
    onResend: () => {},
    form: resendForm,
    status:
      pending && !changingEmail
        ? ("sending" as const)
        : result?.resend === "sent"
          ? ("sent" as const)
          : undefined,
    failed:
      (result?.resend === "failed" && !refusalOutdated(result, outdated)) ||
      (result?.ok === false && result.code === "unavailable"),
  };

  return (
    <>
      <DocumentContinuation
        href={value?.kind === "document" ? value.href : undefined}
      />
      {result?.receipt && email ? (
        <>
          <form
            id={resendForm}
            action={formAction}
            onSubmit={(event) => {
              if (result.emailLink) onCheckedSubmit(event);
              else onSubmit(event);
              if (!event.defaultPrevented) setChangingEmail(false);
            }}
            hidden
          >
            <HiddenFields
              values={{
                intent: result.emailLink ? "resend_email_link" : "resend",
                email,
              }}
            />
          </form>
          {result.signUp && (
            <form
              id={changeEmailForm}
              action={formAction}
              onSubmit={(event) => {
                onSubmit(event);
                if (!event.defaultPrevented) setChangingEmail(true);
              }}
              hidden
            >
              <HiddenFields values={{ intent: "change_email" }} />
            </form>
          )}
          {result.emailLink ? (
            <SignInConfirmationSentView
              email={email}
              resend={resend}
              challenge={challenge}
              challengeField={result.resend !== "sent" && challengeField}
              notice={refused ? refusalNotice(result, outdated) : undefined}
              signInHref={signInHref}
            />
          ) : (
            <SignUpEmailSentView
              email={email}
              resend={resend}
              notice={
                resend.failed ? refusalNotice(result, outdated) : undefined
              }
              {...(hosted && {
                providers: props.providers.map(({ name }) => name),
              })}
              changeEmailForm={result.signUp ? changeEmailForm : undefined}
              signInHref={signInHref}
            />
          )}
        </>
      ) : (
        <>
          <form
            id={providerForm}
            action={formAction}
            onSubmit={onCheckedSubmit}
            hidden
          >
            <HiddenFields values={{ intent: "oidc" }} />
          </form>
          <SignUpView
            {...props}
            key={entryEmail}
            emailOnly={hosted}
            passwordHintHidden={Boolean(result?.fields?.password?.isRule)}
            entry={{ ...props.entry, email: entryEmail }}
            initialDraft={result?.draft}
            refused={refusedPassword(result)}
            usernameChoice={
              !hosted && props.methods.password ? { suggestion } : undefined
            }
            errors={errors}
            focusKey={result}
            notice={refusalNotice(result, outdated)}
            busy={busy}
            challenge={challenge}
            onSignIn={
              signInHref
                ? (draft) => {
                    openAuthEntry(signInHref, draft);
                  }
                : undefined
            }
            onSubmit={() => {}}
            onProvider={() => {}}
            controls={controls}
            providerForm={providerForm}
            challengeField={challengeField}
          />
        </>
      )}
    </>
  );
}
