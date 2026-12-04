"use client";

import { Button } from "@lorebay/ui/button";
import { FocusedPageFacts } from "@lorebay/ui/focused-page";
import { Seal } from "@lorebay/ui/seal";
import { useState } from "react";
import {
  AccountAuthPanel,
  AccountFocused,
  AccountPasswordField,
  type AccountFormAction,
  type AccountFormControls,
  type AccountNotice,
} from "../sign-up/account-parts";

export type NewPasswordViewProps = {
  initialPassword?: string;
  passwordRule?: string;
  notice?: AccountNotice;
  error?: string;
  offline?: boolean;
  busy?: boolean;
  onSubmit: (password: string) => void;
  formAction?: AccountFormAction;
  controls?: AccountFormControls;
};

export function NewPasswordView({
  initialPassword = "",
  passwordRule,
  notice,
  error,
  offline,
  busy,
  onSubmit,
  formAction,
  controls,
}: NewPasswordViewProps) {
  const [password, setPassword] = useState(initialPassword);

  return (
    <AccountAuthPanel
      title="Set a new password"
      errors={error}
      notice={notice}
      offline={offline}
      busy={busy ? "submit" : undefined}
      submitLabel="Save password"
      loadingLabel="Saving your password…"
      action={formAction}
      controls={controls}
      onSubmit={() => {
        onSubmit(password);
      }}
    >
      <AccountPasswordField
        label="New password"
        autoComplete="new-password"
        value={password}
        onChange={setPassword}
        error={error}
        hint={passwordRule}
        readOnly={busy}
      />
    </AccountAuthPanel>
  );
}

export type PasswordSavedViewProps = {
  action: { label: string; href?: string; onOpen: () => void };
  cliSignedOut?: boolean;
};

export function PasswordSavedView({
  action,
  cliSignedOut = true,
}: PasswordSavedViewProps) {
  return (
    <AccountFocused
      title="Your password is saved"
      trust={<Seal pose="approved" size="moment" />}
      actionLayout="stack"
      description="Every other browser signed in to your account is signed out."
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          render={action.href ? <a href={action.href} /> : undefined}
          onClick={action.href ? undefined : action.onOpen}
        >
          {action.label}
        </Button>
      }
    >
      <FocusedPageFacts
        rows={[
          ...(cliSignedOut ? ([["The CLI", "signed out"]] as const) : []),
          ["Your agents", "still connected"],
        ]}
      />
    </AccountFocused>
  );
}
