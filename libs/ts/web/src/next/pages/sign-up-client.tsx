"use client";

import { useId, useState } from "react";
import type { AuthChallenge } from "../../views/account/accounts/sign-up/account-parts";
import { passwordRule } from "../../views/account/accounts/sign-up/account-validation";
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
  useEntryDraft,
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
      result?.resend === "failed" ||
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
              onSubmit(event);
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
            <SignInConfirmationSentView email={email} resend={resend} />
          ) : (
            <SignUpEmailSentView
              email={email}
              resend={resend}
              changeEmailForm={result.signUp ? changeEmailForm : undefined}
            />
          )}
        </>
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
          <SignUpView
            {...props}
            key={entryEmail}
            entry={{ ...props.entry, email: entryEmail }}
            initialDraft={result?.draft}
            passwordRule={passwordRule}
            usernameChoice={
              !hosted && props.methods.password ? { suggestion } : undefined
            }
            errors={result?.fields}
            notice={refusalNotice(result, outdated)}
            busy={busy}
            challenge={challenge}
            onHostedStart={hosted ? () => {} : undefined}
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
            emailControls={{
              ...controls,
              hidden: <HiddenFields values={{ intent: "email_link" }} />,
            }}
            providerForm={providerForm}
            challengeField={
              botCheck && (
                <BotCheck
                  config={botCheck}
                  delivery={delivery}
                  answer={result}
                  onChallenge={setChallenge}
                  onFail={setOutdated}
                />
              )
            }
          />
        </>
      )}
    </>
  );
}
