"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FocusedPageFacts, FocusedPageLead } from "@lorebay/ui/focused-page";
import type { Translate } from "@lorebay/ui/messages";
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

function computerWords(t: Translate, device: string) {
  return device === unnamedComputer
    ? t("web.account.cliCode.unnamedComputer")
    : device;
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

export type CliStep = { question: string };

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
  const t = useTranslations();
  const brand = t("brand");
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
          ? step.question
          : t.rich("web.account.cliCode.title", {
              brand,
              device: () => <bdi>{computerWords(t, device)}</bdi>,
              code: () => <bdi dir="ltr">{code}</bdi>,
            })
      }
      titleSize="section"
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          loading={busy}
          loadingLabel={t(
            step
              ? "web.account.cliCode.confirming"
              : "web.account.cliCode.signingIn",
          )}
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
          {t("web.account.cliCode.confirm")}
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
          {t("web.account.cliCode.cancel")}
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
        <strong>
          <bdi dir="ltr">{code}</bdi>
        </strong>
        <span>{t("web.account.cliCode.checkTerminal")}</span>
      </div>
      <FocusedPageFacts
        rows={[
          [
            t("web.account.cliCode.facts.device"),
            <bdi key="device">{device}</bdi>,
          ],
          ...(asked
            ? ([
                [
                  t("web.account.cliCode.facts.asked"),
                  <bdi key="asked" dir="ltr">
                    {asked}
                  </bdi>,
                ],
              ] as const)
            : []),
          ...(expires
            ? ([
                [
                  t("web.account.cliCode.facts.expires"),
                  <bdi key="expires" dir="ltr">
                    {expires}
                  </bdi>,
                ],
              ] as const)
            : []),
          ...(email
            ? ([
                [
                  t("web.account.cliCode.facts.signedInAs"),
                  <bdi key="email" dir="ltr">
                    {email}
                  </bdi>,
                ],
              ] as const)
            : []),
        ]}
      />
      {available.length > 1 && (
        <fieldset className={styles.namespaces} disabled={busy || offline}>
          <legend id={namespaceLabel}>
            {t("web.account.cliCode.worksIn")}
          </legend>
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
  const t = useTranslations();
  const id = useId();
  const [code, setCode] = useState(initialCode);
  const error = invalid ? t("web.account.cliCode.refusal") : undefined;

  return (
    <AccountFocused
      title={t("web.account.cliCode.enterTitle")}
      titleSize="section"
      primaryAction={
        <Button
          size="lg"
          variant="primary"
          type="submit"
          form={id}
          loading={busy}
          disabled={offline}
          loadingLabel={t("web.account.cliCode.checkingCode")}
        >
          {t("web.account.cliCode.continue")}
        </Button>
      }
    >
      <AccountAlert offline={offline} notice={notice} />
      <AccountForm
        id={id}
        busy={busy || offline}
        errors={error}
        focusKey={invalid}
        getHref={getHref}
        onSubmit={() => {
          onSubmit(code);
        }}
      >
        <AccountTextField
          label={t("web.account.cliCode.codeLabel")}
          name="code"
          autoComplete="one-time-code"
          value={code}
          onChange={setCode}
          error={error}
          hint={t("web.account.cliCode.codeHint")}
          readOnly={busy}
          code
        />
      </AccountForm>
    </AccountFocused>
  );
}

export function CliCodeLapsedView() {
  const t = useTranslations();
  return (
    <AccountFocused
      title={t("web.account.cliCode.lapsedTitle")}
      titleSize="section"
      description={
        <FocusedPageLead>{t("web.account.cliCode.refusal")}</FocusedPageLead>
      }
    />
  );
}

export function CliNotSignedInView({ step }: { step?: CliStep } = {}) {
  const t = useTranslations();
  return (
    <AccountFocused
      title={t(
        step
          ? "web.account.cliCode.declinedStep"
          : "web.account.cliCode.declined",
        { brand: t("brand") },
      )}
      titleSize="section"
    />
  );
}

export type CliSignedInViewProps = { device: string; freshSignIn?: boolean };

export function CliSignedInView({ device, freshSignIn }: CliSignedInViewProps) {
  const t = useTranslations();
  const brand = t("brand");
  return (
    <AccountFocused
      title={
        freshSignIn
          ? t("web.account.cliCode.signedInStep", { brand })
          : t.rich("web.account.cliCode.signedIn", {
              brand,
              device: () => <bdi>{computerWords(t, device)}</bdi>,
            })
      }
      trust={<Seal pose="approved" size="moment" />}
    />
  );
}
