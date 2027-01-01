"use client";

import { AuthPanel, AuthPanelFieldLabel } from "@lorebay/ui/auth-panel";
import { Button } from "@lorebay/ui/button";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { Input } from "@lorebay/ui/input";
import { Link } from "@lorebay/ui/link";
import { Logo } from "@lorebay/ui/logo";
import { Notice } from "@lorebay/ui/notice";
import { OAuthButton, OAuthButtons } from "@lorebay/ui/oauth-buttons";
import { OrDivider } from "@lorebay/ui/or-divider";
import {
  PasswordInput,
  PasswordInputControl,
  PasswordInputToggle,
} from "@lorebay/ui/password-input";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useTranslations } from "#translator";
import type {
  ComponentProps,
  Ref,
  SubmitEvent,
  SubmitEventHandler,
  ReactNode,
} from "react";
import { followRouteLink } from "../../../../shell/route-navigation";
import { filled } from "../../../../slots";
import { useContext, useId, useLayoutEffect, useRef, useState } from "react";
import { LanguageSlotContext } from "../language-slot";
import styles from "./account-parts.module.css";
import { validation } from "./account-validation";

const isolate = (value: string) => `\u2068${value}\u2069`;

export type AccountProvider = { id: string; name: string };
export type AccountMethods = {
  password: boolean;
  emailLink: boolean;
  passkey: boolean;
};
export type AccountBusy =
  "submit" | "email-link" | "resend" | "passkey" | { provider: string };
export type AccountFormAction = (formData: FormData) => void | Promise<void>;
export type AccountFormControls = {
  action: AccountFormAction;
  onSubmit?: SubmitEventHandler<HTMLFormElement>;
  hidden?: ReactNode;
};
export type AccountNotice = {
  message: ReactNode;
  tone?: "danger" | "warning" | "info";
};

export type AuthChallenge = {
  /** "running" is unseen, "waiting" holds a press, "refused" is the server's answer while the next check runs. */
  state: "running" | "waiting" | "refused" | "failed" | "checking" | "ready";
  /** Absent where the check can't run again in this document. */
  onRetry?: () => void;
  /** Keeps a submission until the running check ends, then sends it once. */
  hold?: (form: HTMLFormElement, submitter: HTMLElement | null) => void;
};

export { passwordRule } from "./account-validation";

export type ProviderRefusal =
  | { kind: "allowlist" | "unfinished" }
  | { kind: "unverified-email"; provider?: AccountProvider; sentence?: string };

function ProviderRefusalText({ refusal }: { refusal: ProviderRefusal }) {
  const t = useTranslations();
  switch (refusal.kind) {
    case "allowlist":
      return t("web.account.entry.allowlist");
    case "unfinished":
      return t("web.account.entry.unfinished");
    case "unverified-email":
      if (refusal.sentence) return refusal.sentence;
      if (refusal.provider)
        return t.rich("web.account.entry.unverifiedEmailNamed", {
          provider: () => <bdi>{refusal.provider?.name}</bdi>,
        });
      return t("web.account.entry.unverifiedEmail");
  }
}

export function providerRefusalNotice(refusal: ProviderRefusal): AccountNotice {
  switch (refusal.kind) {
    case "allowlist":
    case "unverified-email":
      return {
        tone: "warning",
        message: <ProviderRefusalText refusal={refusal} />,
      };
    case "unfinished":
      return { message: <ProviderRefusalText refusal={refusal} /> };
  }
}

function AccountOfflineText() {
  const t = useTranslations();
  return t("web.account.entry.offline");
}

export function AccountAlert({
  notice,
  offline,
  ref,
}: {
  notice?: AccountNotice;
  offline?: boolean;
  ref?: Ref<HTMLDivElement>;
}) {
  if (!offline && !notice) return null;

  return (
    <Notice
      variant="tinted"
      tone={offline ? "warning" : (notice?.tone ?? "danger")}
      role="alert"
      tabIndex={ref ? -1 : undefined}
      ref={ref}
    >
      <span className={styles.noticeText}>
        {offline ? <AccountOfflineText /> : notice?.message}
      </span>
    </Notice>
  );
}

/** True while the person sees an action wait: for a retry, or with a press held. */
export function isChecking(challenge: AuthChallenge | undefined) {
  return challenge?.state === "checking" || challenge?.state === "waiting";
}

/** True while an action must wait for the check, which keeps a submission given as `event`; a failed check runs again. */
export function holdForChallenge(
  challenge: AuthChallenge | undefined,
  event?: SubmitEvent<HTMLFormElement>,
) {
  if (isChecking(challenge)) return true;
  if (challenge?.hold && event) {
    challenge.hold(event.currentTarget, event.nativeEvent.submitter);
    return true;
  }
  if (challenge?.state !== "failed" || !challenge.onRetry) return false;
  challenge.onRetry();
  return true;
}

function showsCheckNotice({ state }: AuthChallenge) {
  return state === "refused" || state === "failed" || state === "checking";
}

function ChallengeNoticeContent({
  challenge,
  disabled,
  offline,
  refusal,
  next,
}: {
  challenge: AuthChallenge;
  disabled?: boolean;
  offline?: boolean;
  refusal?: AccountNotice;
  next: string;
}) {
  const t = useTranslations();
  const detail = offline ? t("web.account.entry.offline") : refusal?.message;
  return (
    <>
      <span>{t(validation.securityCheck)}</span>
      {challenge.onRetry && (
        <>
          {" "}
          <RetryLink
            onClick={challenge.onRetry}
            waiting={challenge.state === "checking"}
            disabled={disabled || offline}
            next={next}
          />
        </>
      )}
      {detail && (
        <>
          <br />
          {detail}
        </>
      )}
    </>
  );
}

export function challengeNotice(
  challenge: AuthChallenge | undefined,
  {
    disabled,
    offline,
    refusal,
    next,
  }: {
    disabled?: boolean;
    offline?: boolean;
    /** The server's answer: beside a check that can run again, in place of one that can't. */
    refusal?: AccountNotice;
    /** The ID of the button that takes the focus from Try again when the notice goes. */
    next: string;
  },
): AccountNotice | undefined {
  if (!challenge || !showsCheckNotice(challenge)) return refusal;
  if (refusal && !challenge.onRetry) return refusal;
  return {
    message: (
      <ChallengeNoticeContent
        challenge={challenge}
        disabled={disabled}
        offline={offline}
        refusal={refusal}
        next={next}
      />
    ),
  };
}

function RetryLink({
  next,
  ...props
}: Omit<ComponentProps<typeof NoticeLink>, "ref" | "children"> & {
  next: string;
}) {
  const t = useTranslations();
  const link = useRef<HTMLButtonElement>(null);

  // Only a layout effect's cleanup runs while the leaving link still has the focus.
  useLayoutEffect(() => {
    const node = link.current;
    return () => {
      if (document.activeElement !== node) return;
      // Until this commit ends, the next button can be disabled or about to leave with its page.
      queueMicrotask(() => {
        const box = document.querySelector<HTMLElement>(
          "[data-check-open] iframe",
        );
        box?.focus();
        if (!box || document.activeElement !== box)
          document.getElementById(next)?.focus();
      });
    };
  }, [next]);

  return (
    <NoticeLink {...props} ref={link}>
      {t("web.account.entry.tryAgain")}
    </NoticeLink>
  );
}

export function ChallengeStatus({ challenge }: { challenge?: AuthChallenge }) {
  const t = useTranslations();
  const state = challenge?.state;
  const [last, setLast] = useState<{
    state: typeof state;
    retryFailed: boolean;
  }>();
  if (last?.state !== state)
    setLast({
      state,
      // The notice is an alert, so it already reads out a failure that brings it in.
      retryFailed: last?.state === "checking" && state === "failed",
    });

  // Once shown it stays: a live region reads out only words that go into it later.
  if (!challenge || !last) return null;
  const unseen = isChecking(challenge)
    ? t("web.account.entry.checking")
    : last.retryFailed && t(validation.securityCheck);
  return (
    <p role="status" className={styles.challengeStatus} data-state={state}>
      {state === "ready"
        ? t("web.account.entry.securityCheckReady")
        : unseen && <VisuallyHidden>{unseen}</VisuallyHidden>}
    </p>
  );
}

export function UsernameSuggestion({
  suggestion,
  name,
  value,
  disabled,
  onUse,
}: {
  suggestion: string;
  /** Posts the suggestion where the form works without script. */
  name?: string;
  value?: string;
  disabled?: boolean;
  onUse: () => void;
}) {
  const t = useTranslations();
  return (
    <>
      {/* Enter presses a form's first submit button, which must send what the person typed. */}
      {name && <button type="submit" hidden disabled={disabled} />}
      <Button
        className={styles.suggestion}
        size="sm"
        type={name ? "submit" : "button"}
        name={name}
        value={value}
        formNoValidate={name ? true : undefined}
        disabled={disabled}
        onClick={(event) => {
          event.preventDefault();
          onUse();
        }}
      >
        {t.rich("web.account.entry.useSuggestion", {
          suggestion: () => <bdi>{suggestion}</bdi>,
        })}
      </Button>
    </>
  );
}

export function AccountLink({
  id,
  ref,
  onClick,
  href,
  form,
  children,
  disabled,
  waiting,
  className,
}: {
  id?: string;
  /** The button, where the link has no `href`. */
  ref?: Ref<HTMLButtonElement>;
  onClick?: () => void;
  href?: string;
  form?: string;
  children: ReactNode;
  disabled?: boolean;
  /** Blocks the action without taking the focus off it. */
  waiting?: boolean;
  className?: string;
}) {
  if (href && !disabled) {
    return (
      <Link
        id={id}
        href={href}
        className={className}
        onClick={(event) => {
          followRouteLink(event, href, onClick);
        }}
      >
        {children}
      </Link>
    );
  }
  return (
    <Link
      render={
        <button
          id={id}
          ref={ref}
          type={form && !waiting ? "submit" : "button"}
          form={form}
          disabled={disabled}
          aria-disabled={waiting || undefined}
        />
      }
      className={className}
      onClick={form || waiting ? undefined : onClick}
    >
      {children}
    </Link>
  );
}

export function NoticeLink(
  props: Omit<ComponentProps<typeof AccountLink>, "className">,
) {
  return <AccountLink {...props} className={styles.noticeLink} />;
}

export function AccountProviders({
  choices,
  busy,
  disabled,
  onPick,
  divider = true,
  form,
  waiting = false,
}: {
  choices: readonly AccountProvider[];
  busy?: AccountBusy;
  disabled?: boolean;
  onPick: (provider: string) => void;
  divider?: boolean;
  form?: string;
  /** Blocks the buttons without taking the focus off the pressed one. */
  waiting?: boolean;
}) {
  const t = useTranslations();
  if (choices.length === 0) return null;
  return (
    <>
      <OAuthButtons
        visibleLimit={2}
        foldLabel={t("web.account.entry.otherWaysToSignIn")}
      >
        {choices.map((provider) => {
          const props = {
            type: form ? ("submit" as const) : ("button" as const),
            form,
            name: form ? "provider" : undefined,
            value: form ? provider.id : undefined,
            loading: typeof busy === "object" && busy.provider === provider.id,
            loadingLabel: t("web.account.entry.openingProvider", {
              name: isolate(provider.name),
            }),
            disabled: disabled || waiting || busy !== undefined,
            focusableWhenDisabled: waiting,
            onClick: form
              ? undefined
              : () => {
                  onPick(provider.id);
                },
            children: t.rich("web.account.entry.continueWithProvider", {
              name: () => <bdi>{provider.name}</bdi>,
            }),
          };
          return (
            <OAuthButton key={provider.id} provider={provider} {...props} />
          );
        })}
      </OAuthButtons>
      {divider && <OrDivider>{t("web.account.entry.or")}</OrDivider>}
    </>
  );
}

type FieldProps = {
  label: string;
  name: string;
  value: string;
  onChange: (value: string) => void;
  error?: string;
  hint?: string;
  invalid?: boolean;
  "aria-describedby"?: string;
  readOnly?: boolean;
  required?: boolean;
};

export function AccountTextField({
  label,
  name,
  value,
  onChange,
  error,
  hint,
  invalid,
  "aria-describedby": describedBy,
  readOnly,
  autoFocus,
  autoComplete,
  type = "text",
  code,
  required,
}: FieldProps & {
  autoFocus?: boolean;
  autoComplete: string;
  type?: "text" | "email";
  code?: boolean;
}) {
  return (
    <Field name={name} invalid={invalid ?? Boolean(error)}>
      <FieldLabel>{label}</FieldLabel>
      <Input
        dir={!code && autoComplete === "name" ? "auto" : "ltr"}
        aria-required
        aria-describedby={describedBy}
        required={required}
        autoFocus={autoFocus}
        type={type}
        autoComplete={autoComplete}
        autoCapitalize={
          code
            ? "characters"
            : type === "email" ||
                ["username", "one-time-code"].includes(autoComplete)
              ? "none"
              : undefined
        }
        spellCheck={
          type === "email" ||
          ["username", "one-time-code"].includes(autoComplete) ||
          code
            ? false
            : undefined
        }
        value={value}
        onValueChange={onChange}
        readOnly={readOnly}
        className={code ? styles.codeInput : undefined}
      />
      <FieldNote error={error} hint={hint} />
    </Field>
  );
}

/** A typed password, emptied by each new `refused` so it is typed again. */
export function useRefusablePassword(initial: string, refused?: object) {
  const [password, setPassword] = useState(initial);
  const [seen, setSeen] = useState(refused);
  if (refused !== seen) {
    setSeen(refused);
    if (refused) setPassword("");
  }
  return [password, setPassword] as const;
}

export function AccountPasswordField({
  label,
  name = "password",
  value,
  onChange,
  error,
  hint,
  hintHidden = false,
  "aria-describedby": describedBy,
  autoComplete,
  aside,
  readOnly,
  required,
}: Omit<FieldProps, "name" | "hint"> & {
  name?: string;
  autoComplete: "current-password" | "new-password";
  aside?: ReactNode;
  hint?: ReactNode;
  /** Hides the hint when the error already states the same rule. */
  hintHidden?: boolean;
  required?: boolean;
}) {
  return (
    <Field name={name} invalid={Boolean(error)}>
      <AuthPanelFieldLabel aside={aside}>
        <FieldLabel>{label}</FieldLabel>
      </AuthPanelFieldLabel>
      <PasswordInput
        value={value}
        onValueChange={onChange}
        autoComplete={autoComplete}
        readOnly={readOnly}
        required={required}
      >
        <PasswordInputControl aria-required aria-describedby={describedBy} />
        <PasswordInputToggle />
      </PasswordInput>
      {hint && !hintHidden && <FieldDescription>{hint}</FieldDescription>}
      <FieldNote error={error} />
    </Field>
  );
}

function FieldNote({ error, hint }: { error?: string; hint?: string }) {
  if (error) return <FieldError match>{error}</FieldError>;
  return hint ? <FieldDescription>{hint}</FieldDescription> : null;
}

export function AccountForm({
  id,
  busy,
  errors,
  focusKey,
  onSubmit,
  action,
  controls,
  challenge,
  checksEmailLink,
  getHref,
  children,
}: {
  id: string;
  busy?: boolean;
  errors?: object | string;
  /** A stable refusal or submission identity that triggers focus without comparing error words. */
  focusKey?: unknown;
  onSubmit: () => void;
  action?: AccountFormAction;
  controls?: AccountFormControls;
  challenge?: AuthChallenge;
  /** True where the server checks the email link too, as sign-up does. */
  checksEmailLink?: boolean;
  getHref?: string;
  children: ReactNode;
}) {
  const form = useRef<HTMLFormElement>(null);
  const focusTarget = focusKey !== undefined ? focusKey : errors;
  const previous = useRef(focusTarget);

  useLayoutEffect(() => {
    if (errors && focusTarget !== previous.current) {
      form.current
        ?.querySelector<HTMLInputElement>('input[aria-invalid="true"]')
        ?.focus();
    }
    previous.current = focusTarget;
  }, [errors, focusTarget]);

  return (
    <form
      action={controls?.action ?? action ?? getHref}
      method={controls || action ? undefined : getHref ? "get" : "post"}
      id={id}
      ref={form}
      className={styles.fields}
      noValidate
      onSubmit={(event) => {
        if (getHref) return;
        // The server runs no check for most buttons with their own intent.
        const { submitter } = event.nativeEvent;
        const checked =
          submitter?.getAttribute("name") !== "intent" ||
          (checksEmailLink && submitter.getAttribute("value") === "email_link");
        if (busy || (checked && holdForChallenge(challenge, event)))
          event.preventDefault();
        else if (controls) controls.onSubmit?.(event);
        else {
          event.preventDefault();
          onSubmit();
        }
      }}
    >
      {controls?.hidden}
      {children}
    </form>
  );
}

export function NewAccountNotice({ children }: { children?: ReactNode }) {
  return filled(children) ? (
    <div className={styles.newAccountNotice}>{children}</div>
  ) : null;
}

export function AccountAuthPanel({
  title,
  description,
  align,
  notice,
  noticeBeforeProviders = false,
  fieldAlert,
  before,
  newAccountNotice,
  offline,
  busy,
  loadingLabel,
  submitLabel,
  submitIntent = "submit",
  submitDisabled,
  onSubmit,
  action,
  controls,
  challenge,
  checksEmailLink,
  formId,
  errors,
  focusKey,
  providers,
  alternative,
  footer,
  children,
}: {
  title: string;
  description?: ReactNode;
  align?: "top" | "center";
  notice?: AccountNotice;
  noticeBeforeProviders?: boolean;
  /** Alert placed directly below the form fields (for example wrong credentials). */
  fieldAlert?: AccountNotice;
  before?: ReactNode;
  newAccountNotice?: ReactNode;
  offline?: boolean;
  busy?: AccountBusy;
  loadingLabel: string;
  submitLabel: string;
  submitIntent?: "submit" | "email-link";
  submitDisabled?: boolean;
  onSubmit?: () => void;
  action?: AccountFormAction;
  controls?: AccountFormControls;
  challenge?: AuthChallenge;
  checksEmailLink?: boolean;
  formId?: string;
  errors?: object | string;
  focusKey?: unknown;
  providers?: ReactNode;
  alternative?: ReactNode;
  footer?: ReactNode;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const language = useContext(LanguageSlotContext);
  const generatedId = useId();
  const id = formId ?? generatedId;
  const submitId = useId();
  const checking = isChecking(challenge) && busy === undefined;
  const needsCheck = challenge !== undefined && showsCheckNotice(challenge);
  const alertFirst = noticeBeforeProviders || needsCheck || !providers;
  const hasProviders = Boolean(providers);
  const disabled = busy !== undefined || offline || submitDisabled;
  const alert = (
    <AccountAlert
      notice={challengeNotice(challenge, {
        disabled: busy !== undefined,
        offline,
        refusal: notice,
        next: submitId,
      })}
      offline={offline && !needsCheck}
    />
  );
  return (
    <AuthPanel
      fullScreen
      align={align}
      title={title}
      description={description}
      footer={footer}
      bottom={
        language != null ? (
          <div className={styles.languageFooter}>{language}</div>
        ) : undefined
      }
    >
      {before && <div className={styles.newAccountNotice}>{before}</div>}
      {alertFirst && alert}
      {hasProviders && <NewAccountNotice>{newAccountNotice}</NewAccountNotice>}
      {providers}
      {!alertFirst && alert}
      {onSubmit && (
        <>
          <AccountForm
            id={id}
            busy={disabled}
            errors={errors}
            focusKey={focusKey}
            onSubmit={onSubmit}
            action={action}
            controls={controls}
            challenge={challenge}
            checksEmailLink={checksEmailLink}
          >
            {children}
            {fieldAlert && <AccountAlert notice={fieldAlert} />}
            <ChallengeStatus challenge={challenge} />
          </AccountForm>
          {!hasProviders && (
            <NewAccountNotice>{newAccountNotice}</NewAccountNotice>
          )}
          <Button
            id={submitId}
            size="lg"
            variant="primary"
            type="submit"
            form={id}
            loading={checking || busy === "submit" || busy === submitIntent}
            loadingLabel={
              checking ? t("web.account.entry.checking") : loadingLabel
            }
            disabled={disabled}
          >
            {submitLabel}
          </Button>
        </>
      )}
      {!onSubmit && !hasProviders && (
        <NewAccountNotice>{newAccountNotice}</NewAccountNotice>
      )}
      {alternative && <div className={styles.alternatives}>{alternative}</div>}
    </AuthPanel>
  );
}

export function AccountFocused({
  title,
  titleDescribedBy,
  footer,
  ...props
}: Omit<ComponentProps<typeof FocusedPage>, "brand" | "fullScreen"> & {
  titleDescribedBy?: string;
}) {
  const language = useContext(LanguageSlotContext);
  return (
    <FocusedPage
      {...props}
      fullScreen
      brand={<Logo size="lg" />}
      title={<h1 aria-describedby={titleDescribedBy}>{title}</h1>}
      footer={footer}
      bottom={
        language != null ? (
          <div className={styles.languageFooter}>{language}</div>
        ) : undefined
      }
    />
  );
}
