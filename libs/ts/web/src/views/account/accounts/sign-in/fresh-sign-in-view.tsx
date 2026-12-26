"use client";

import { Avatar, AvatarFallback, AvatarImage } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import { useTranslations } from "#translator";
import { useId, useState } from "react";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  AccountPasswordField,
  AccountProviders,
  AccountTextField,
  type AccountBusy,
  type AccountNotice,
  type AccountProvider,
} from "../sign-up/account-parts";
import styles from "./fresh-sign-in-view.module.css";

export type FreshSignInViewProps = {
  title: string;
  person: { name: string; email: string; initial: string; avatarUrl?: string };
  providers: readonly AccountProvider[];
  initialPassword?: string;
  error?: string;
  notice?: AccountNotice;
  offline?: boolean;
  busy?: AccountBusy;
  confirmation?: {
    label: string;
    blockedReason?: string;
    codeRequired?: boolean;
    codeError?: string;
    codeRule?: string;
    tone?: "danger" | "primary";
  };
  onCancel: () => void;
  onSubmit: (password: string, code?: string) => void;
  onProvider: (provider: string) => void;
};

export function FreshSignInView({
  title,
  person,
  providers,
  initialPassword = "",
  error,
  notice,
  offline,
  busy,
  confirmation,
  onCancel,
  onSubmit,
  onProvider,
}: FreshSignInViewProps) {
  const t = useTranslations();
  const id = useId();
  const [password, setPassword] = useState(initialPassword);
  const [code, setCode] = useState("");
  const validCode = !confirmation?.codeRequired || code.trim().length > 0;
  const blockedReason = confirmation?.blockedReason;
  const signInUnavailable = offline || Boolean(blockedReason);
  const blocked =
    busy !== undefined ||
    signInUnavailable ||
    (confirmation != null && (!password || !validCode));

  return (
    <AccountFocused
      title={title}
      titleSize="section"
      primaryAction={
        <Button
          size="lg"
          variant={confirmation ? (confirmation.tone ?? "danger") : "primary"}
          type="submit"
          form={id}
          loading={busy === "submit"}
          loadingLabel={t("web.account.freshSignIn.loading")}
          disabled={blocked}
        >
          {confirmation?.label ?? t("web.account.freshSignIn.submit")}
        </Button>
      }
      secondaryAction={
        <Button size="lg" disabled={busy !== undefined} onClick={onCancel}>
          {t("web.account.freshSignIn.cancel")}
        </Button>
      }
    >
      <div className={styles.person}>
        <Avatar size="lg" aria-hidden="true">
          {person.avatarUrl && <AvatarImage src={person.avatarUrl} alt="" />}
          <AvatarFallback>{person.initial}</AvatarFallback>
        </Avatar>
        <span className={styles.identity}>
          <strong>
            <bdi>{person.name}</bdi>
          </strong>
          <span>
            <bdi>{person.email}</bdi>
          </span>
        </span>
      </div>
      <AccountProviders
        choices={providers}
        busy={busy}
        disabled={signInUnavailable}
        onPick={(provider) => {
          if (!signInUnavailable && !busy) onProvider(provider);
        }}
      />
      <AccountAlert
        notice={
          blockedReason ? { tone: "warning", message: blockedReason } : notice
        }
        offline={offline}
      />
      <AccountForm
        id={id}
        busy={busy !== undefined}
        errors={error}
        onSubmit={() => {
          if (!blocked)
            onSubmit(password, confirmation?.codeRequired ? code : undefined);
        }}
      >
        <AccountPasswordField
          label={t("web.account.freshSignIn.passwordLabel")}
          autoComplete="current-password"
          value={password}
          onChange={setPassword}
          error={error}
          readOnly={busy !== undefined}
        />
        {confirmation?.codeRequired && (
          <AccountTextField
            label={t("web.account.freshSignIn.codeLabel")}
            name="code"
            value={code}
            autoComplete="one-time-code"
            readOnly={busy !== undefined}
            onChange={setCode}
            hint={confirmation.codeRule}
            error={confirmation.codeError}
          />
        )}
      </AccountForm>
    </AccountFocused>
  );
}
