"use client";

import { Button } from "@lorebay/ui/button";
import { Seal } from "@lorebay/ui/seal";
import { useTranslations } from "#translator";
import {
  AccountAuthPanel,
  AccountFocused,
  AccountPasswordField,
  useRefusablePassword,
  type AccountFormAction,
  type AccountFormControls,
  type AccountNotice,
} from "../sign-up/account-parts";

export type NewPasswordViewProps = {
  initialPassword?: string;
  passwordRule?: string;
  notice?: AccountNotice;
  error?: string;
  /** Asks for the password a second time, with that field's error. */
  confirm?: { error?: string };
  /** A new object for each answer that refused the password. */
  refused?: object;
  offline?: boolean;
  busy?: boolean;
  onSubmit: (password: string) => void;
  onEdit?: () => void;
  formAction?: AccountFormAction;
  controls?: AccountFormControls;
};

export function NewPasswordView({
  initialPassword = "",
  passwordRule,
  notice,
  error,
  confirm,
  refused,
  offline,
  busy,
  onSubmit,
  onEdit,
  formAction,
  controls,
}: NewPasswordViewProps) {
  const t = useTranslations();
  const [password, setPassword] = useRefusablePassword(
    initialPassword,
    refused,
  );
  const [repeated, setRepeated] = useRefusablePassword("", refused);

  return (
    <AccountAuthPanel
      title="Set a new password"
      errors={error ?? confirm?.error}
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
        onChange={(value) => {
          setPassword(value);
          onEdit?.();
        }}
        error={error}
        hint={passwordRule}
        readOnly={busy}
      />
      {confirm && (
        <AccountPasswordField
          label={t("web.account.newPassword.confirm")}
          name="confirm"
          autoComplete="new-password"
          value={repeated}
          onChange={(value) => {
            setRepeated(value);
            onEdit?.();
          }}
          error={confirm.error}
          readOnly={busy}
        />
      )}
    </AccountAuthPanel>
  );
}

export type PasswordSavedViewProps = {
  action: { label: string; href?: string; onOpen: () => void };
};

export function PasswordSavedView({ action }: PasswordSavedViewProps) {
  return (
    <AccountFocused
      title="Your password is saved"
      trust={<Seal pose="approved" size="moment" />}
      actionLayout="stack"
      description="Your other devices are signed out. Your connected tools still work."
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
    />
  );
}
