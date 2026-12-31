"use client";

import { browserTimeZone, slugFromName } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import { useTranslations } from "#translator";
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
  useRefusablePassword,
  AccountProviders,
  AccountTextField,
  holdForChallenge,
  isChecking,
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
import { validation } from "./account-validation";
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
  methods: AccountMethods;
  signUp: "open" | "invite_only" | "allowlist" | "closed";
  setupLink?: { addressFor?: string; namesAddress?: boolean; org?: string };
  passwordRule?: string;
  /** Hides the password hint when the password error already states the same rule. */
  passwordHintHidden?: boolean;
  /** Asks for the address alone, where the account is named when the address is confirmed. */
  emailOnly?: boolean;
  /** A new object for each answer that refused the password. */
  refused?: object;
  initialDraft?: Partial<SignUpDraft>;
  errors?: Partial<SignUpDraft>;
  focusKey?: unknown;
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
  newAccountNotice?: ReactNode;
};

function subscribeTimeZone() {
  return () => {};
}

function usernameFromName(name: string) {
  const suggested = slugFromName(name);
  if (!suggested) return name.trim() ? "person" : "";
  if (!isReservedRoot(suggested)) return suggested;
  const stem = suggested.slice(0, 61).replace(/-+$/u, "");
  return `${stem}-2`;
}

export function SignUpView({
  entry,
  providers,
  methods,
  signUp,
  setupLink,
  passwordRule,
  passwordHintHidden,
  emailOnly = false,
  refused,
  initialDraft,
  errors,
  focusKey,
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
  newAccountNotice,
}: SignUpViewProps) {
  const t = useTranslations();
  const mainFormId = useId();
  const [name, setName] = useState(initialDraft?.name ?? "");
  const [email, setEmail] = useState(
    initialDraft?.email ?? setupLink?.addressFor ?? entry?.email ?? "",
  );
  const [password, setPassword] = useRefusablePassword(
    initialDraft?.password ?? "",
    refused,
  );
  const [username, setUsername] = useState(
    initialDraft?.username ??
      (usernameChoice ? usernameFromName(initialDraft?.name ?? "") : ""),
  );
  const chosenUsername = useRef(Boolean(initialDraft?.username));
  const [editedTimeZone, setTimeZone] = useState<string>();
  const deviceTimeZone = useSyncExternalStore(
    subscribeTimeZone,
    browserTimeZone,
    () => "",
  );
  const timeZone = editedTimeZone ?? initialDraft?.timeZone ?? deviceTimeZone;
  const askTimeZone =
    errors?.timeZone !== undefined || editedTimeZone !== undefined;
  const timeZoneField = (
    <AccountTextField
      label={t("web.account.signUp.timeZoneLabel")}
      name="timeZone"
      autoComplete="off"
      value={timeZone}
      hint={t("web.account.signUp.timeZoneHint")}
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
  const checking = isChecking(challenge) && busy === undefined;
  const passwordForm = methods.password;
  const linkOnly = methods.emailLink && !passwordForm;
  const accountFields = passwordForm && !emailOnly;
  const showForm = !closed && (passwordForm || methods.emailLink);
  let lead: ReactNode;
  if (closed) lead = t("web.account.signUp.closedLead");
  else if (setupLink?.addressFor)
    lead = t.rich("web.account.signUp.setupLinkAddress", {
      address: () => <EmailAddress address={setupLink.addressFor ?? ""} />,
    });
  else if (setupLink?.namesAddress)
    lead = t("web.account.signUp.setupLinkUnnamed");
  else if (setupLink?.org)
    lead = t.rich("web.account.signUp.setupLinkOrg", {
      org: () => <bdi>{setupLink.org}</bdi>,
    });

  return (
    <AccountAuthPanel
      title={t("web.account.signUp.title", { brand: t("brand") })}
      description={lead}
      notice={closed ? undefined : (refusalNotice ?? notice)}
      before={signUpNotice}
      newAccountNotice={
        !closed && (showForm || providers.length > 0 || methods.passkey)
          ? newAccountNotice
          : undefined
      }
      noticeBeforeProviders={refusal?.kind === "allowlist"}
      errors={errors}
      focusKey={focusKey}
      offline={closed ? undefined : offline}
      busy={busy}
      challenge={closed ? undefined : challenge}
      checksEmailLink
      submitLabel={
        linkOnly
          ? t("web.account.signUp.emailLink")
          : t("web.account.signUp.submit")
      }
      submitIntent={linkOnly ? "email-link" : "submit"}
      submitDisabled={linkOnly && !onEmailLink && !controls}
      controls={controls}
      formId={mainFormId}
      loadingLabel={
        linkOnly
          ? t("web.account.signUp.sendingLink")
          : t("web.account.signUp.loading")
      }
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
        !closed &&
        providers.length > 0 && (
          <AccountProviders
            choices={providers}
            form={providerForm}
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
                loadingLabel={t("web.account.signUp.sendingLink")}
                onClick={
                  controls
                    ? undefined
                    : () => {
                        if (!holdForChallenge(challenge))
                          onEmailLink?.(email, currentEntry);
                      }
                }
              >
                {t("web.account.signUp.emailLink")}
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
                {t("web.account.signUp.passkey")}
              </Button>
            )}
          </>
        )
      }
      footer={
        (signInHref || onSignIn) && (
          <span>
            {t.rich("web.account.signUp.haveAccount", {
              link: (children) => (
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
                  {children}
                </AccountLink>
              ),
            })}
          </span>
        )
      }
    >
      {accountFields && (
        <AccountTextField
          label={t("web.account.signUp.nameLabel")}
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
        label={t("web.account.signUp.emailLabel")}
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
          label={t("web.account.signUp.passwordLabel")}
          autoComplete="new-password"
          value={password}
          onChange={setPassword}
          error={errors?.password}
          hint={passwordRule}
          hintHidden={passwordHintHidden}
          readOnly={busy !== undefined}
        />
      )}
      {accountFields && usernameChoice && (
        <div className={parts.usernameGroup}>
          <AccountTextField
            label={t("web.account.signUp.usernameLabel")}
            name="username"
            autoComplete="username"
            value={username}
            hint={t(validation.usernameRule)}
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
