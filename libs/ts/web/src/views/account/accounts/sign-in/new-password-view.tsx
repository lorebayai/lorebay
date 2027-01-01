"use client";

import { Button } from "@lorebay/ui/button";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { Seal } from "@lorebay/ui/seal";
import { useTranslations } from "#translator";
import { useId } from "react";
import { EmailAddress } from "../../../../shell/dialog-parts";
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
  accountEmail?: string;
  /** Warns that saving replaces another account's active browser session. */
  switchesBrowser?: boolean;
  initialPassword?: string;
  passwordRule?: string;
  /** Hides the password hint when the password error already states the same rule. */
  passwordHintHidden?: boolean;
  notice?: AccountNotice;
  error?: string;
  focusKey?: unknown;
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
  accountEmail,
  switchesBrowser,
  initialPassword = "",
  passwordRule,
  passwordHintHidden,
  notice,
  error,
  focusKey,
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
  const accountLeadId = useId();
  const [password, setPassword] = useRefusablePassword(
    initialPassword,
    refused,
  );
  const [repeated, setRepeated] = useRefusablePassword("", refused);

  return (
    <AccountAuthPanel
      align={confirm ? undefined : "center"}
      title={t("web.account.newPassword.title")}
      description={
        accountEmail ? (
          <FocusedPageLead
            id={accountLeadId}
            lines={[
              t.rich("web.account.newPassword.forAccount", {
                address: () => <EmailAddress address={accountEmail} />,
              }),
              ...(switchesBrowser
                ? [t("web.account.newPassword.switchesBrowser")]
                : []),
            ]}
          />
        ) : undefined
      }
      errors={error ?? confirm?.error}
      focusKey={focusKey}
      notice={notice}
      offline={offline}
      busy={busy ? "submit" : undefined}
      submitLabel={t("web.account.newPassword.submit")}
      loadingLabel={t("web.account.newPassword.loading")}
      action={formAction}
      controls={controls}
      onSubmit={() => {
        onSubmit(password);
      }}
    >
      <AccountPasswordField
        label={t("web.account.newPassword.label")}
        autoComplete="new-password"
        aria-describedby={accountEmail ? accountLeadId : undefined}
        value={password}
        onChange={(value) => {
          setPassword(value);
          onEdit?.();
        }}
        error={error}
        hint={passwordRule}
        hintHidden={passwordHintHidden}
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
  const t = useTranslations();
  return (
    <AccountFocused
      title={t("web.account.newPassword.savedTitle")}
      trust={<Seal pose="approved" size="moment" />}
      actionLayout="stack"
      description={t("web.account.newPassword.savedDescription")}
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
