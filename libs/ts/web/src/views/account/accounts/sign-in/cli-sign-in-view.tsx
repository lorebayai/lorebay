"use client";

import { Button } from "@lorebay/ui/button";
import { FocusedPageFacts, FocusedPageLead } from "@lorebay/ui/focused-page";
import {
  NativeRadioGroup,
  RadioGroup,
  RadioOption,
} from "@lorebay/ui/radio-group";
import { Seal } from "@lorebay/ui/seal";
import { useId, useState } from "react";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  AccountTextField,
  type AccountFormControls,
  type AccountNotice,
} from "../sign-up/account-parts";
import styles from "./cli-sign-in-view.module.css";
import { unnamedComputer } from "./unnamed-computer";

const cliCodeRefusal =
  "That code doesn't match a waiting sign-in, or it lapsed. Run lorebay login again.";

function computerWords(device: string) {
  return device === unnamedComputer ? "an unnamed computer" : device;
}

export type CliNamespace = {
  id: string;
  name: string;
  address?: string;
  disabled?: boolean;
};

function namespaceDescription(address?: string) {
  return address ? (
    <bdi dir="ltr" className={styles.address}>
      {address}
    </bdi>
  ) : undefined;
}

export type CliStep = { label: string };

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
  onCancel: () => void;
  refusal?: string | AccountNotice;
  controls?: AccountFormControls;
  /** Offers the choice as form controls until the page's script runs. */
  native?: boolean;
} & (
  | { step?: undefined; onConfirm: (namespace: string) => void }
  | { step: CliStep; onConfirm: () => void }
);

export function CliSignInView({
  code,
  device,
  asked,
  expires,
  email,
  step,
  namespace,
  namespaces,
  busy,
  offline,
  onNamespaceChange,
  onConfirm,
  onCancel,
  refusal,
  controls,
  native,
}: CliSignInViewProps) {
  const namespaceLabel = useId();
  const formId = useId();
  const available = step ? [] : namespaces.filter((option) => !option.disabled);
  const selected =
    available.length === 1
      ? available[0]?.id
      : available.find((option) => option.id === namespace)?.id;
  return (
    <AccountFocused
      title={
        step
          ? `Confirm ${step.label} from the Lorebay CLI on ${computerWords(device)}? Code ${code}`
          : `Sign in the Lorebay CLI on ${computerWords(device)}? Code ${code}`
      }
      titleSize="section"
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          loading={busy}
          loadingLabel={step ? "Confirming…" : "Signing in…"}
          disabled={(!step && !selected && !native) || offline}
          type={controls ? "submit" : "button"}
          form={controls ? formId : undefined}
          name={controls ? "decision" : undefined}
          value={controls ? "confirm" : undefined}
          onClick={
            controls
              ? undefined
              : () => {
                  if (step) onConfirm();
                  else if (selected) onConfirm(selected);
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
        notice={typeof refusal === "string" ? { message: refusal } : refusal}
      />
      {controls && (
        <form
          id={formId}
          action={controls.action}
          onSubmit={controls.onSubmit}
          className={styles.fields}
        >
          {/* Enter on a native radio presses the form's first submit button, which would be Cancel. */}
          {native && (
            <button type="submit" name="decision" value="confirm" hidden />
          )}
          {controls.hidden}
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
      {available.length > 1 && (
        <fieldset className={styles.namespaces} disabled={busy || offline}>
          <legend id={namespaceLabel}>Works in</legend>
          {native ? (
            <NativeRadioGroup
              aria-labelledby={namespaceLabel}
              name="namespace"
              form={formId}
              options={available.map((option) => ({
                value: option.id,
                label: option.name,
                description: namespaceDescription(option.address),
              }))}
              defaultValue={selected}
              onPicked={onNamespaceChange}
            />
          ) : (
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
                  label={option.name}
                  description={namespaceDescription(option.address)}
                />
              ))}
            </RadioGroup>
          )}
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
  notice?: AccountNotice;
};

export function CliCodeView({
  initialCode = "",
  invalid,
  busy,
  offline,
  onSubmit,
  getHref,
  notice,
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
      <AccountAlert offline={offline} notice={notice} />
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

export function CliNotSignedInView({ step }: { step?: CliStep } = {}) {
  return (
    <AccountFocused
      title={
        step
          ? "Not confirmed. The Lorebay CLI won't go on."
          : "The Lorebay CLI is not signed in"
      }
      titleSize="section"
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
          : `The Lorebay CLI on ${computerWords(device)} is signed in. You can close this.`
      }
      trust={<Seal pose="approved" size="moment" />}
    />
  );
}
