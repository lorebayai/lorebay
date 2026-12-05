"use client";

import { Button } from "@lorebay/ui/button";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { Input } from "@lorebay/ui/input";
import { Logo } from "@lorebay/ui/logo";
import { PageHeader } from "@lorebay/ui/page-header";
import { useId, useState } from "react";
import {
  AccountAlert,
  AccountForm,
  type AccountFormControls,
} from "../sign-up/account-parts";
import styles from "./username-view.module.css";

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
  const nextSuggestion = refusal?.suggestion;
  const disabled = busy || offline;
  const canSubmit = !disabled && username.trim().length > 0;
  return (
    <FocusedPage
      fullScreen
      brand={<Logo />}
      title={<PageHeader title="Choose your username" />}
      primaryAction={
        <Button
          size="lg"
          type="submit"
          form={id}
          variant="primary"
          loading={busy}
          disabled={controls ? disabled : !canSubmit}
        >
          Continue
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
        <Field name="username" invalid={Boolean(refusal)}>
          <FieldLabel>Username</FieldLabel>
          <div className={styles.address}>
            <bdi>{usernameWebBase(webBase)}/</bdi>
            <Input
              autoComplete="username"
              autoCapitalize="none"
              spellCheck={false}
              value={username}
              onValueChange={setUsername}
              readOnly={disabled}
              required
            />
          </div>
          {refusal && <FieldError match>{refusal.sentence}</FieldError>}
          {nextSuggestion && (
            <Button
              type={controls ? "submit" : "button"}
              name={controls ? "suggestion" : undefined}
              value={controls ? nextSuggestion : undefined}
              variant="ghost"
              size="page-action"
              disabled={disabled}
              onClick={(event) => {
                if (controls) event.preventDefault();
                setUsername(nextSuggestion);
              }}
            >
              Use {nextSuggestion}
            </Button>
          )}
        </Field>
      </AccountForm>
    </FocusedPage>
  );
}
