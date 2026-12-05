"use client";

import { Button } from "@lorebay/ui/button";
import { FocusedPageFacts, FocusedPageLead } from "@lorebay/ui/focused-page";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import { Seal } from "@lorebay/ui/seal";
import { useId, useState, type ReactNode } from "react";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  AccountTextField,
  type AccountFormControls,
} from "../sign-up/account-parts";
import styles from "./cli-sign-in-view.module.css";

export const cliCodeRefusal =
  "That code doesn't match a waiting sign-in, or it lapsed. Run lorebay login again.";

export type CliNamespace = {
  id: string;
  name: string;
  kind?: "org" | "personal";
  disabled?: boolean;
};

export type CliSignInViewProps = {
  code: string;
  device: string;
  asked?: string;
  expires?: string;
  email?: string;
  namespace: string;
  namespaces: readonly CliNamespace[];
  busy?: boolean;
  offline?: boolean;
  onNamespaceChange: (namespace: string) => void;
  onConfirm: (namespace: string) => void;
  onCancel: () => void;
  refusal?: string;
  controls?: AccountFormControls;
  nativeChoice?: ReactNode;
};

export function CliSignInView({
  code,
  device,
  asked,
  expires,
  email,
  namespace,
  namespaces,
  busy,
  offline,
  onNamespaceChange,
  onConfirm,
  onCancel,
  refusal,
  controls,
  nativeChoice,
}: CliSignInViewProps) {
  const namespaceLabel = useId();
  const formId = useId();
  const available = namespaces.filter((option) => !option.disabled);
  const selected =
    available.length === 1
      ? available[0]?.id
      : available.find((option) => option.id === namespace)?.id;
  return (
    <AccountFocused
      title={`Sign in the Lorebay CLI on ${device}? Code ${code}`}
      titleSize="section"
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          loading={busy}
          loadingLabel="Signing in…"
          disabled={(!selected && !nativeChoice) || offline}
          type={controls ? "submit" : "button"}
          form={controls ? formId : undefined}
          name={controls ? "decision" : undefined}
          value={controls ? "confirm" : undefined}
          onClick={
            controls
              ? undefined
              : () => {
                  if (selected) onConfirm(selected);
                }
          }
        >
          Confirm
        </Button>
      }
      secondaryAction={
        <Button
          size="lg"
          disabled={busy}
          type={controls ? "submit" : "button"}
          form={controls ? formId : undefined}
          name={controls ? "decision" : undefined}
          value={controls ? "decline" : undefined}
          onClick={controls ? undefined : onCancel}
        >
          Cancel
        </Button>
      }
    >
      <AccountAlert
        offline={offline}
        notice={refusal ? { message: refusal } : undefined}
      />
      {controls && (
        <form id={formId} action={controls.action} onSubmit={controls.onSubmit}>
          {controls.hidden}
          {nativeChoice}
        </form>
      )}
      <div className={styles.code}>
        <strong>{code}</strong>
        <span>Check that your terminal shows this code.</span>
      </div>
      <FocusedPageFacts
        rows={[
          ["Device", device],
          ...(asked ? ([["Asked", asked]] as const) : []),
          ...(expires ? ([["Expires", expires]] as const) : []),
          ...(email ? ([["Signed in as", email]] as const) : []),
        ]}
      />
      {available.length > 1 && !nativeChoice && (
        <fieldset className={styles.namespaces} disabled={busy || offline}>
          <legend id={namespaceLabel}>Works in</legend>
          <RadioGroup
            aria-labelledby={namespaceLabel}
            disabled={busy || offline}
            value={selected ?? ""}
            onValueChange={(next) => {
              if (
                next !== null &&
                available.some((option) => option.id === next)
              )
                onNamespaceChange(next);
            }}
          >
            {available.map((option) => (
              <RadioOption
                key={option.id}
                value={option.id}
                label={
                  option.kind === "personal"
                    ? `${option.name}, your Personal namespace`
                    : option.name
                }
              />
            ))}
          </RadioGroup>
        </fieldset>
      )}
    </AccountFocused>
  );
}

export type CliCodeViewProps = {
  initialCode?: string;
  invalid?: boolean;
  busy?: boolean;
  offline?: boolean;
  onSubmit: (code: string) => void;
  getHref?: string;
};

export function CliCodeView({
  initialCode = "",
  invalid,
  busy,
  offline,
  onSubmit,
  getHref,
}: CliCodeViewProps) {
  const id = useId();
  const [code, setCode] = useState(initialCode);
  const error = invalid ? cliCodeRefusal : undefined;

  return (
    <AccountFocused
      title="Sign the CLI in"
      titleSize="section"
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          type="submit"
          form={id}
          loading={busy}
          disabled={offline}
          loadingLabel="Checking the code…"
        >
          Continue
        </Button>
      }
    >
      <AccountAlert offline={offline} />
      <AccountForm
        id={id}
        busy={busy || offline}
        errors={error}
        getHref={getHref}
        onSubmit={() => {
          onSubmit(code);
        }}
      >
        <AccountTextField
          label="Code"
          name="code"
          autoComplete="one-time-code"
          value={code}
          onChange={setCode}
          error={error}
          hint="Your terminal shows it."
          readOnly={busy}
          code
        />
      </AccountForm>
    </AccountFocused>
  );
}

export function CliCodeLapsedView() {
  return (
    <AccountFocused
      title="This code has lapsed"
      titleSize="section"
      description={<FocusedPageLead>{cliCodeRefusal}</FocusedPageLead>}
    />
  );
}

export type CliSignedInViewProps = { device: string; freshSignIn?: boolean };

export function CliSignedInView({ device, freshSignIn }: CliSignedInViewProps) {
  return (
    <AccountFocused
      title={
        freshSignIn
          ? "Confirmed. Go back to the Lorebay CLI."
          : `The Lorebay CLI on ${device} is signed in. You can close this.`
      }
      trust={<Seal pose="approved" size="moment" />}
    />
  );
}
