"use client";

import { Button } from "@lorebay/ui/button";
import type { SignInProviderLogo } from "@lorebay/ui/oauth-buttons";
import {
  useSyncExternalStore,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { isReservedRoot } from "../../../../routes/reserved";
import { EmailAddress } from "../../../../shell/dialog-parts";
import {
  AccountAuthPanel,
  ChallengeStatus,
  AccountLink,
  AccountPasswordField,
  AccountProviders,
  AccountTextField,
  holdForChallenge,
  providerRefusalNotice,
  UsernameSuggestion,
  type AccountBusy,
  type AccountFormControls,
  type AccountMethods,
  type AccountNotice,
  type AccountProvider,
  type AuthChallenge,
  type ProviderRefusal,
} from "./account-parts";
import parts from "./account-parts.module.css";
import { usernameRule } from "./account-validation";
import type { AccountEntry } from "./entry-context";

export type SignUpDraft = {
  name: string;
  email: string;
  password: string;
  username?: string;
  timeZone?: string;
};

export type SignUpViewProps = {
  entry?: AccountEntry;
  providers: readonly AccountProvider[];
  providerLogos?: Readonly<Record<string, SignInProviderLogo>>;
  methods: AccountMethods;
  signUp: "open" | "invite_only" | "allowlist" | "closed";
  setupLink?: { addressFor?: string; namesAddress?: boolean; org?: string };
  passwordRule?: string;
  /** Asks for the address alone, where the account is named when the address is confirmed. */
  emailOnly?: boolean;
  initialDraft?: Partial<SignUpDraft>;
  errors?: Partial<SignUpDraft>;
  refusal?: ProviderRefusal;
  offline?: boolean;
  busy?: AccountBusy;
  challenge?: AuthChallenge;
  notice?: AccountNotice;
  signInHref?: string;
  onSignIn?: (entry: AccountEntry) => void;
  onSubmit: (draft: SignUpDraft, entry: AccountEntry) => void;
  onProvider: (provider: string, entry: AccountEntry) => void;
  onEmailLink?: (email: string, entry: AccountEntry) => void;
  onPasskey?: (entry: AccountEntry) => void;
  usernameChoice?: { suggestion?: string };
  controls?: AccountFormControls;
  providerForm?: string;
  challengeField?: ReactNode;
  signUpNotice?: ReactNode;
};

function subscribeTimeZone() {
  return () => {};
}

function deviceZone() {
  return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

function usernameFromName(name: string) {
  const suggested = name
    .normalize("NFKD")
    .toLowerCase()
    .replace(/\p{Mark}+/gu, "")
    .replace(/[^a-z0-9]+/gu, "-")
    .replace(/^-+|-+$/gu, "")
    .slice(0, 63)
    .replace(/-+$/u, "");
  return suggested && (suggested.length < 3 || isReservedRoot(suggested))
    ? `${suggested}-2`
    : suggested;
}

export function SignUpView({
  entry,
  providers,
  providerLogos,
  methods,
  signUp,
  setupLink,
  passwordRule,
  emailOnly = false,
  initialDraft,
  errors,
  refusal,
  offline,
  busy,
  challenge,
  notice,
  signInHref,
  onSignIn,
  onSubmit,
  onProvider,
  onEmailLink,
  onPasskey,
  usernameChoice,
  controls,
  providerForm,
  challengeField,
  signUpNotice,
}: SignUpViewProps) {
  const mainFormId = useId();
  const [name, setName] = useState(initialDraft?.name ?? "");
  const [email, setEmail] = useState(
    initialDraft?.email ?? setupLink?.addressFor ?? entry?.email ?? "",
  );
  const [password, setPassword] = useState(initialDraft?.password ?? "");
  const [username, setUsername] = useState(
    initialDraft?.username ??
      (usernameChoice ? usernameFromName(initialDraft?.name ?? "") : ""),
  );
  const chosenUsername = useRef(Boolean(initialDraft?.username));
  const [editedTimeZone, setTimeZone] = useState<string>();
  const deviceTimeZone = useSyncExternalStore(
    subscribeTimeZone,
    deviceZone,
    () => "",
  );
  const timeZone = editedTimeZone ?? initialDraft?.timeZone ?? deviceTimeZone;
  const askTimeZone =
    errors?.timeZone !== undefined || editedTimeZone !== undefined;
  const timeZoneField = (
    <AccountTextField
      label="Time zone"
      name="timeZone"
      autoComplete="off"
      value={timeZone}
      hint="Use a time zone like Europe/Berlin or UTC."
      error={errors?.timeZone}
      readOnly={busy !== undefined}
      onChange={setTimeZone}
    />
  );

  const currentEntry = { ...entry, email };
  const refusalNotice = refusal && providerRefusalNotice(refusal);
  const closed =
    signUp === "closed" || (signUp === "invite_only" && !setupLink);
  const cannotSubmit = offline || busy !== undefined;
  const checking = challenge?.state === "checking" && busy === undefined;
  const passwordForm = methods.password;
  const linkOnly = methods.emailLink && !passwordForm;
  const accountFields = passwordForm && !emailOnly;
  const showForm = !closed && (passwordForm || methods.emailLink);
  let lead: ReactNode;
  if (closed)
    lead = "Sign-up on this server is open only to people its admins let in.";
  else if (setupLink?.addressFor)
    lead = (
      <>
        Sign up with <EmailAddress address={setupLink.addressFor} />, the email
        address this setup link was made for.
      </>
    );
  else if (setupLink?.namesAddress)
    lead = "Sign up with the email address this setup link was made for.";
  else if (setupLink?.org) lead = `Sign up to join ${setupLink.org}.`;

  return (
    <AccountAuthPanel
      title="Create your Lorebay account"
      description={lead}
      notice={closed ? undefined : (refusalNotice ?? notice)}
      before={signUpNotice}
      noticeBeforeProviders={refusal?.kind === "allowlist"}
      errors={errors}
      offline={closed ? undefined : offline}
      busy={busy}
      challenge={closed ? undefined : challenge}
      checksEmailLink
      submitLabel={linkOnly ? "Email me a sign-in link" : "Create account"}
      submitIntent={linkOnly ? "email-link" : "submit"}
      submitDisabled={linkOnly && !onEmailLink && !controls}
      controls={controls}
      formId={mainFormId}
      loadingLabel={linkOnly ? "Sending the link…" : "Creating your account…"}
      onSubmit={
        showForm
          ? () => {
              if (passwordForm)
                onSubmit(
                  {
                    name,
                    email,
                    password,
                    timeZone,
                    ...(usernameChoice && { username }),
                  },
                  currentEntry,
                );
              else onEmailLink?.(email, currentEntry);
            }
          : undefined
      }
      providers={
        !closed && (
          <AccountProviders
            choices={providers}
            form={providerForm}
            logos={providerLogos}
            busy={busy}
            disabled={offline}
            waiting={checking}
            divider={showForm || methods.passkey}
            onPick={(provider) => {
              if (!holdForChallenge(challenge))
                onProvider(provider, currentEntry);
            }}
          />
        )
      }
      alternative={
        !closed && (
          <>
            {/* The server checks a provider press too, so the check is drawn without a form. */}
            {!showForm && challengeField && (
              <>
                {challengeField}
                <ChallengeStatus challenge={challenge} />
              </>
            )}
            {!linkOnly && methods.emailLink && (
              <Button
                size="lg"
                type={controls ? "submit" : "button"}
                form={controls ? mainFormId : undefined}
                name={controls && "intent"}
                value={controls && "email_link"}
                disabled={
                  cannotSubmit || checking || (!onEmailLink && !controls)
                }
                focusableWhenDisabled={checking}
                loading={busy === "email-link"}
                loadingLabel="Sending the link…"
                onClick={
                  controls
                    ? undefined
                    : () => {
                        if (!holdForChallenge(challenge))
                          onEmailLink?.(email, currentEntry);
                      }
                }
              >
                Email me a sign-in link
              </Button>
            )}
            {methods.passkey && (
              <Button
                size="lg"
                type="button"
                disabled={cannotSubmit || !onPasskey}
                loading={busy === "passkey"}
                onClick={() => onPasskey?.(currentEntry)}
              >
                Sign in with a passkey
              </Button>
            )}
          </>
        )
      }
      footer={
        (signInHref || onSignIn) && (
          <>
            Have an account?{" "}
            <AccountLink
              href={signInHref}
              onClick={
                onSignIn &&
                (() => {
                  onSignIn(currentEntry);
                })
              }
              disabled={busy !== undefined}
            >
              Sign in
            </AccountLink>
          </>
        )
      }
    >
      {accountFields && (
        <AccountTextField
          label="Name"
          name="name"
          autoComplete="name"
          value={name}
          onChange={(value) => {
            setName(value);
            if (usernameChoice && !chosenUsername.current)
              setUsername(usernameFromName(value));
          }}
          error={errors?.name}
          readOnly={busy !== undefined}
        />
      )}
      <AccountTextField
        label="Email"
        name="email"
        type="email"
        autoComplete="email"
        value={email}
        onChange={setEmail}
        error={errors?.email}
        readOnly={busy !== undefined}
      />
      {accountFields && (
        <AccountPasswordField
          label="Password"
          autoComplete="new-password"
          value={password}
          onChange={setPassword}
          error={errors?.password}
          hint={passwordRule}
          readOnly={busy !== undefined}
        />
      )}
      {accountFields && usernameChoice && (
        <div className={parts.usernameGroup}>
          <AccountTextField
            label="Username"
            name="username"
            autoComplete="username"
            value={username}
            hint={usernameRule}
            error={errors?.username}
            readOnly={busy !== undefined}
            onChange={(value) => {
              chosenUsername.current = true;
              setUsername(value);
            }}
          />
          {usernameChoice.suggestion && (
            <UsernameSuggestion
              suggestion={usernameChoice.suggestion}
              name={controls && "intent"}
              value={controls && "use_suggestion"}
              disabled={cannotSubmit}
              onUse={() => {
                chosenUsername.current = true;
                setUsername(usernameChoice.suggestion ?? "");
              }}
            />
          )}
        </div>
      )}
      {accountFields &&
        (askTimeZone ? (
          timeZoneField
        ) : deviceTimeZone ? (
          <input type="hidden" name="timeZone" value={timeZone} />
        ) : (
          <noscript>{timeZoneField}</noscript>
        ))}
      {passwordForm &&
        providerForm &&
        providers.length > 0 &&
        Object.entries(
          emailOnly ? { email } : { name, email, username, timeZone },
        ).map(([field, value]) => (
          <input
            key={field}
            type="hidden"
            form={providerForm}
            name={field}
            value={value}
          />
        ))}
      {showForm && challengeField}
    </AccountAuthPanel>
  );
}
