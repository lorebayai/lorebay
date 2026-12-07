"use client";

import { Button } from "@lorebay/ui/button";
import type { SignInProviderLogo } from "@lorebay/ui/oauth-buttons";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { Link } from "@lorebay/ui/link";
import {
  useSyncExternalStore,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { isReservedRoot } from "../../../../routes/reserved";
import {
  AccountAuthPanel,
  AccountForm,
  AccountLink,
  accountOfflineMessage,
  AccountPasswordField,
  AccountProviders,
  AccountTextField,
  providerRefusalNotice,
  type AccountBusy,
  type AccountFormControls,
  type AccountMethods,
  type AccountNotice,
  type AccountProvider,
  type ProviderRefusal,
} from "./account-parts";
import type { AccountEntry } from "./entry-context";

export type SignUpDraft = {
  name: string;
  email: string;
  password: string;
  username?: string;
  timeZone?: string;
};

export type AuthChallenge = {
  state: "failed" | "checking" | "ready";
  onRetry: () => void;
};

export type SignUpViewProps = {
  entry?: AccountEntry;
  providers: readonly AccountProvider[];
  providerLogos?: Readonly<Record<string, SignInProviderLogo>>;
  methods: AccountMethods;
  signUp: "open" | "invite_only" | "allowlist" | "closed";
  setupLink?: { addressFor?: string; namesAddress?: boolean; org?: string };
  passwordRule: string;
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
  onHostedStart?: (entry: AccountEntry) => void;
  onEmailLink?: (email: string, entry: AccountEntry) => void;
  onPasskey?: (entry: AccountEntry) => void;
  usernameChoice?: { suggestion?: string };
  controls?: AccountFormControls;
  emailControls?: AccountFormControls;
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
  initialDraft,
  errors,
  refusal,
  offline,
  busy,
  challenge,
  notice: suppliedNotice,
  signInHref,
  onSignIn,
  onSubmit,
  onProvider,
  onHostedStart,
  onEmailLink,
  onPasskey,
  usernameChoice,
  controls,
  emailControls,
  providerForm,
  challengeField,
  signUpNotice,
}: SignUpViewProps) {
  const emailFormId = useId();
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

  const currentEntry = { ...entry, email };
  const checking = challenge?.state === "checking";
  const needsCheck = challenge && challenge.state !== "ready";
  const refusalNotice = refusal && providerRefusalNotice(refusal);
  const providerMessage = offline
    ? accountOfflineMessage
    : refusalNotice?.message;
  const notice = needsCheck
    ? {
        message: (
          <>
            <span>
              We couldn’t finish the security check. Your details are kept.
            </span>{" "}
            <AccountLink
              onClick={challenge.onRetry}
              disabled={checking || busy !== undefined || offline}
            >
              Try again
            </AccountLink>
            {providerMessage && (
              <>
                <br />
                {providerMessage}
              </>
            )}
          </>
        ),
      }
    : (refusalNotice ?? suppliedNotice);
  const closed =
    signUp === "closed" || (signUp === "invite_only" && !setupLink);
  const cannotSubmit = offline || busy !== undefined;
  const passwordForm = methods.password && !onHostedStart;
  const emailOnly = methods.emailLink && !passwordForm && !onHostedStart;
  const showForm =
    !closed && (passwordForm || methods.emailLink || onHostedStart);
  let lead: string | undefined;
  if (closed)
    lead = "Sign-up on this server is open only to people its admins let in.";
  else if (setupLink?.addressFor)
    lead = `Sign up with ${setupLink.addressFor}, the email address this setup link was made for.`;
  else if (setupLink?.namesAddress)
    lead = "Sign up with the email address this setup link was made for.";
  else if (setupLink?.org) lead = `Sign up to join ${setupLink.org}.`;

  return (
    <AccountAuthPanel
      title="Create your Lorebay account"
      description={lead && <FocusedPageLead>{lead}</FocusedPageLead>}
      notice={closed ? undefined : notice}
      before={signUpNotice}
      noticeBeforeProviders={needsCheck || refusal?.kind === "allowlist"}
      errors={errors}
      offline={closed || needsCheck ? undefined : offline}
      busy={checking ? "submit" : busy}
      submitLabel={emailOnly ? "Email me a sign-in link" : "Create account"}
      submitIntent={emailOnly ? "email-link" : "submit"}
      submitDisabled={emailOnly && !onEmailLink && !controls}
      controls={controls}
      formId={mainFormId}
      loadingLabel={
        checking
          ? "Checking…"
          : emailOnly
            ? "Sending the link…"
            : onHostedStart
              ? "Opening…"
              : "Creating your account…"
      }
      onSubmit={
        showForm
          ? () => {
              if (cannotSubmit) return;
              if (challenge?.state === "failed") challenge.onRetry();
              if (needsCheck) return;
              if (onHostedStart) onHostedStart({ returnTo: entry?.returnTo });
              else if (passwordForm)
                onSubmit(
                  {
                    name,
                    email,
                    password,
                    ...(usernameChoice && { username, timeZone }),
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
            busy={needsCheck && busy === "submit" ? undefined : busy}
            disabled={offline}
            divider={Boolean(showForm || methods.passkey)}
            onPick={(provider) => {
              onProvider(provider, currentEntry);
            }}
          />
        )
      }
      alternative={
        !closed && (
          <>
            {onHostedStart && methods.emailLink && (
              <AccountForm
                id={emailFormId}
                busy={cannotSubmit || (!onEmailLink && !emailControls)}
                controls={emailControls}
                errors={errors}
                onSubmit={() => {
                  onEmailLink?.(email, currentEntry);
                }}
              >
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
              </AccountForm>
            )}
            {!emailOnly && methods.emailLink && (
              <Button
                size="lg"
                type={onHostedStart || controls ? "submit" : "button"}
                form={
                  onHostedStart
                    ? emailFormId
                    : controls
                      ? mainFormId
                      : undefined
                }
                name={controls && !onHostedStart ? "intent" : undefined}
                value={controls && !onHostedStart ? "email_link" : undefined}
                disabled={cannotSubmit || (!onEmailLink && !controls)}
                loading={busy === "email-link"}
                loadingLabel="Sending the link…"
                onClick={
                  onHostedStart || controls
                    ? undefined
                    : () => {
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
      {controls && passwordForm && usernameChoice?.suggestion && (
        <button type="submit" hidden disabled={cannotSubmit} />
      )}
      {passwordForm && (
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
      {!onHostedStart && (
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
      )}
      {passwordForm && (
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
      {passwordForm && usernameChoice && (
        <>
          <AccountTextField
            label="Username"
            name="username"
            autoComplete="username"
            value={username}
            error={errors?.username}
            readOnly={busy !== undefined}
            onChange={(value) => {
              chosenUsername.current = true;
              setUsername(value);
            }}
          />
          {usernameChoice.suggestion && (
            <Link
              render={
                <button
                  type={controls ? "submit" : "button"}
                  name={controls ? "intent" : undefined}
                  value={controls ? "use_suggestion" : undefined}
                  formNoValidate={controls ? true : undefined}
                  disabled={cannotSubmit}
                />
              }
              onClick={(event) => {
                event.preventDefault();
                chosenUsername.current = true;
                setUsername(usernameChoice.suggestion ?? "");
              }}
            >
              Use {usernameChoice.suggestion}
            </Link>
          )}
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
        </>
      )}
      {passwordForm &&
        providerForm &&
        providers.length > 0 &&
        Object.entries({ name, email, username, timeZone }).map(
          ([field, value]) => (
            <input
              key={field}
              type="hidden"
              form={providerForm}
              name={field}
              value={value}
            />
          ),
        )}
      {challengeField}
      {challenge && (
        <p
          role="status"
          style={{
            font: "var(--type-body-sm)",
            margin: 0,
            position: challenge.state === "ready" ? undefined : "absolute",
          }}
        >
          {challenge.state === "ready" &&
            "Security check ready. Your details are kept."}
        </p>
      )}
    </AccountAuthPanel>
  );
}
