"use client";

import { Button } from "@lorebay/ui/button";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { browserTimeZone } from "@lorebay/ui/format";
import { SlugInput } from "@lorebay/ui/slug-field";
import { useTranslations } from "#translator";
import { useId, useState, useSyncExternalStore } from "react";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  UsernameSuggestion,
  type AccountFormControls,
} from "../sign-up/account-parts";
import { validation } from "../sign-up/account-validation";

export type UsernameViewProps = {
  suggestion: string;
  webBase: string;
  refusal?: { sentence: string; suggestion?: string };
  focusKey?: unknown;
  busy: boolean;
  offline: boolean;
  onSubmit: (username: string) => void;
  controls?: AccountFormControls;
};

export function usernameWebBase(webBase: string): string {
  return webBase.replace(/^https?:\/\//u, "").replace(/\/+$/u, "");
}

const unchanging = () => () => {};

export function UsernameView({
  suggestion,
  webBase,
  refusal,
  focusKey,
  busy,
  offline,
  onSubmit,
  controls,
}: UsernameViewProps) {
  const t = useTranslations();
  const id = useId();
  const [username, setUsername] = useState(suggestion);
  const timeZone = useSyncExternalStore(unchanging, browserTimeZone, () => "");
  const nextSuggestion = refusal?.suggestion;
  const disabled = busy || offline;
  const canSubmit = !disabled && username.trim().length > 0;
  const rule = t(validation.usernameRule);
  return (
    <AccountFocused
      align="center"
      title={t("web.account.username.title")}
      primaryAction={
        <Button
          size="lg"
          type="submit"
          form={id}
          variant="primary"
          loading={busy}
          loadingLabel={t("web.account.username.loading")}
          disabled={controls ? disabled : !canSubmit}
        >
          {t("web.account.username.submit")}
        </Button>
      }
    >
      <AccountAlert offline={offline} />
      <AccountForm
        id={id}
        busy={disabled}
        errors={refusal?.sentence}
        focusKey={focusKey}
        controls={controls}
        onSubmit={() => {
          if (canSubmit) onSubmit(username.trim());
        }}
      >
        {controls && <input type="hidden" name="timeZone" value={timeZone} />}
        <Field name="username" invalid={Boolean(refusal)}>
          <FieldLabel>{t("web.account.username.label")}</FieldLabel>
          <SlugInput
            prefix={`${usernameWebBase(webBase)}/`}
            autoComplete="username"
            value={username}
            onValueChange={setUsername}
            readOnly={disabled}
            required
          />
          {refusal && <FieldError match>{refusal.sentence}</FieldError>}
          {nextSuggestion && (
            <UsernameSuggestion
              suggestion={nextSuggestion}
              name={controls && "suggestion"}
              value={controls && nextSuggestion}
              disabled={disabled}
              onUse={() => {
                setUsername(nextSuggestion);
              }}
            />
          )}
          {!suggestion && !refusal && (
            <FieldDescription>
              {t("web.account.username.emptyPrompt")}
            </FieldDescription>
          )}
          {refusal && <FieldDescription>{rule}</FieldDescription>}
        </Field>
      </AccountForm>
    </AccountFocused>
  );
}
