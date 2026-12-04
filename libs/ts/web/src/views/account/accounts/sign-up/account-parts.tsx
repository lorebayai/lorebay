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
import {
  OAuthButton,
  OAuthButtons,
  type SignInProviderLogo,
} from "@lorebay/ui/oauth-buttons";
import { OrDivider } from "@lorebay/ui/or-divider";
import {
  PasswordInput,
  PasswordInputControl,
  PasswordInputToggle,
} from "@lorebay/ui/password-input";
import type { ComponentProps, ReactNode } from "react";
import { useId, useLayoutEffect, useRef } from "react";
import styles from "./account-parts.module.css";

export type AccountProvider = { id: string; name: string };
export type AccountMethods = {
  password: boolean;
  emailLink: boolean;
  passkey: boolean;
};
export type AccountBusy =
  "submit" | "email-link" | "passkey" | { provider: string };
export type AccountFormAction = (formData: FormData) => void;
export type AccountNotice = {
  message: ReactNode;
  tone?: "danger" | "warning" | "info";
};

export { passwordRule } from "./account-validation";
export const accountOfflineMessage =
  "You’re offline, so nothing was sent. Try again when you’re back.";

export type ProviderRefusal =
  | { kind: "allowlist" | "unfinished" }
  | { kind: "unverified-email"; provider: AccountProvider };

export function providerRefusalNotice(refusal: ProviderRefusal): AccountNotice {
  switch (refusal.kind) {
    case "allowlist":
      return {
        tone: "warning",
        message:
          "Sign-up is open only to addresses this server’s admins added.",
      };
    case "unfinished":
      return { message: "That sign-in didn't finish. Try again." };
    case "unverified-email":
      return {
        tone: "warning",
        message: `${refusal.provider.name} didn't share a verified email address, so sign up with your email instead.`,
      };
  }
}

export function AccountAlert({
  notice,
  offline,
}: {
  notice?: AccountNotice;
  offline?: boolean;
}) {
  if (!offline && !notice) return null;

  return (
    <Notice
      variant="tinted"
      tone={offline ? "warning" : (notice?.tone ?? "danger")}
      role="alert"
    >
      <span className={styles.noticeText}>
        {offline ? accountOfflineMessage : notice?.message}
      </span>
    </Notice>
  );
}

export function AccountLink({
  onClick,
  href,
  form,
  children,
  disabled,
  className,
}: {
  onClick: () => void;
  href?: string;
  form?: string;
  children: ReactNode;
  disabled?: boolean;
  className?: string;
}) {
  if (href && !disabled) {
    return (
      <Link href={href} className={className}>
        {children}
      </Link>
    );
  }
  return (
    <Link
      render={
        <button
          type={form ? "submit" : "button"}
          form={form}
          disabled={disabled}
        />
      }
      className={className}
      onClick={(event) => {
        if (form) event.preventDefault();
        onClick();
      }}
    >
      {children}
    </Link>
  );
}

export function AccountProviders({
  choices,
  logos,
  busy,
  disabled,
  onPick,
  divider = true,
}: {
  choices: readonly AccountProvider[];
  logos?: Readonly<Record<string, SignInProviderLogo>>;
  busy?: AccountBusy;
  disabled?: boolean;
  onPick: (provider: string) => void;
  divider?: boolean;
}) {
  if (choices.length === 0) return null;
  return (
    <>
      <OAuthButtons>
        {choices.map((provider) => {
          const logo =
            logos && Object.hasOwn(logos, provider.id)
              ? logos[provider.id]
              : undefined;
          const props = {
            type: "button" as const,
            loading: typeof busy === "object" && busy.provider === provider.id,
            loadingLabel: `Opening ${provider.name}…`,
            disabled: disabled || busy !== undefined,
            onClick: () => {
              onPick(provider.id);
            },
            children: `Continue with ${provider.name}`,
          };
          return logo ? (
            <OAuthButton
              key={provider.id}
              provider={{ ...provider, logo }}
              {...props}
            />
          ) : (
            <Button key={provider.id} size="lg" {...props} />
          );
        })}
      </OAuthButtons>
      {divider && <OrDivider>or</OrDivider>}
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
  readOnly?: boolean;
};

export function AccountTextField({
  label,
  name,
  value,
  onChange,
  error,
  hint,
  readOnly,
  autoFocus,
  autoComplete,
  type = "text",
  code,
}: FieldProps & {
  autoFocus?: boolean;
  autoComplete: string;
  type?: "text" | "email";
  code?: boolean;
}) {
  return (
    <Field name={name} invalid={Boolean(error)}>
      <FieldLabel>{label}</FieldLabel>
      <Input
        aria-required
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

export function AccountPasswordField({
  label,
  name = "password",
  value,
  onChange,
  error,
  hint,
  autoComplete,
  aside,
  readOnly,
  required,
}: Omit<FieldProps, "name" | "hint"> & {
  name?: string;
  autoComplete: "current-password" | "new-password";
  aside?: ReactNode;
  hint?: ReactNode;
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
        <PasswordInputControl aria-required />
        <PasswordInputToggle />
      </PasswordInput>
      {hint && <FieldDescription>{hint}</FieldDescription>}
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
  onSubmit,
  action,
  children,
}: {
  id: string;
  busy?: boolean;
  errors?: object | string;
  onSubmit: () => void;
  action?: AccountFormAction;
  children: ReactNode;
}) {
  const form = useRef<HTMLFormElement>(null);
  const previous = useRef(errors);

  useLayoutEffect(() => {
    if (errors && errors !== previous.current) {
      form.current
        ?.querySelector<HTMLInputElement>('input[aria-invalid="true"]')
        ?.focus();
    }
    previous.current = errors;
  }, [errors]);

  return (
    <form
      action={action}
      method={action ? undefined : "post"}
      id={id}
      ref={form}
      className={styles.fields}
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (!busy) onSubmit();
      }}
    >
      {children}
    </form>
  );
}

export function AccountAuthPanel({
  title,
  description,
  notice,
  noticeBeforeProviders = false,
  offline,
  busy,
  loadingLabel,
  submitLabel,
  submitIntent = "submit",
  submitDisabled,
  onSubmit,
  action,
  errors,
  providers,
  alternative,
  footer,
  children,
}: {
  title: string;
  description?: ReactNode;
  notice?: AccountNotice;
  noticeBeforeProviders?: boolean;
  offline?: boolean;
  busy?: AccountBusy;
  loadingLabel: string;
  submitLabel: string;
  submitIntent?: "submit" | "email-link";
  submitDisabled?: boolean;
  onSubmit?: () => void;
  action?: AccountFormAction;
  errors?: object | string;
  providers?: ReactNode;
  alternative?: ReactNode;
  footer?: ReactNode;
  children?: ReactNode;
}) {
  const id = useId();
  const alert = <AccountAlert notice={notice} offline={offline} />;
  return (
    <AuthPanel
      fullScreen
      title={title}
      description={description}
      footer={footer}
    >
      {noticeBeforeProviders && alert}
      {providers}
      {!noticeBeforeProviders && alert}
      {onSubmit && (
        <>
          <AccountForm
            id={id}
            busy={busy !== undefined || offline || submitDisabled}
            errors={errors}
            onSubmit={onSubmit}
            action={action}
          >
            {children}
          </AccountForm>
          <Button
            size="lg"
            variant="primary"
            type="submit"
            form={id}
            loading={busy === submitIntent}
            loadingLabel={loadingLabel}
            disabled={busy !== undefined || offline || submitDisabled}
          >
            {submitLabel}
          </Button>
        </>
      )}
      {alternative}
    </AuthPanel>
  );
}

export function AccountFocused({
  title,
  ...props
}: Omit<ComponentProps<typeof FocusedPage>, "brand" | "fullScreen">) {
  return (
    <FocusedPage
      {...props}
      fullScreen
      brand={<Logo />}
      title={<h1>{title}</h1>}
    />
  );
}
