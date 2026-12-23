"use client";

import { Button } from "@lorebay/ui/button";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { SlugInput } from "@lorebay/ui/slug-field";
import { useId, useState, useSyncExternalStore } from "react";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  UsernameSuggestion,
  type AccountFormControls,
} from "../sign-up/account-parts";
import { usernameRule } from "../sign-up/account-validation";

export type UsernameViewProps = {
  suggestion: string;
  webBase: string;
  refusal?: { sentence: string; suggestion?: string };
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
  busy,
  offline,
  onSubmit,
  controls,
}: UsernameViewProps) {
  const id = useId();
  const [username, setUsername] = useState(suggestion);
  const timeZone = useSyncExternalStore(
    unchanging,
    () => Intl.DateTimeFormat().resolvedOptions().timeZone,
    () => "",
  );
  const nextSuggestion = refusal?.suggestion;
  const disabled = busy || offline;
  const canSubmit = !disabled && username.trim().length > 0;
  return (
    <AccountFocused
      title="Choose your username"
      primaryAction={
        <Button
          size="lg"
          type="submit"
          form={id}
          variant="primary"
          loading={busy}
          loadingLabel="Saving…"
          disabled={controls ? disabled : !canSubmit}
        >
          Confirm
        </Button>
      }
    >
      <AccountAlert offline={offline} />
      <AccountForm
        id={id}
        busy={disabled}
        errors={refusal?.sentence}
        controls={controls}
        onSubmit={() => {
          if (canSubmit) onSubmit(username.trim());
        }}
      >
        {controls && <input type="hidden" name="timeZone" value={timeZone} />}
        <Field name="username" invalid={Boolean(refusal)}>
          <FieldLabel>Username</FieldLabel>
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
          <FieldDescription>
            {!suggestion && "Type a username. "}
            {usernameRule}
          </FieldDescription>
        </Field>
      </AccountForm>
    </AccountFocused>
  );
}
