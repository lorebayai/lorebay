"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { FactList } from "@lorebay/ui/fact-list";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import { useId, useState } from "react";
import { ActionDialog, Choice } from "../../../../shell/dialog-parts";
import { AccountTextField } from "../sign-up/account-parts";
import {
  tokenDraftPolicy,
  type TokenDialog,
  type TokenDraft,
  type TokenNamespace,
} from "./token-model";
import styles from "./tokens-view.module.css";

export function TokenForm({
  dialog,
  namespaces,
  phone,
  onClose,
  onSubmit,
}: {
  dialog: Extract<TokenDialog, { kind: "create" }>;
  namespaces: readonly TokenNamespace[];
  phone: boolean;
  onClose: () => void;
  onSubmit: (draft: TokenDraft) => void;
}) {
  const t = useTranslations();
  const formId = useId();
  const scopeId = useId();
  const [draft, setDraft] = useState(dialog.draft);
  const [nameMissing, setNameMissing] = useState(false);
  const { namespace, space, restriction, allowed } = tokenDraftPolicy(
    draft,
    namespaces,
  );
  const allSpaces = t("web.account.tokens.form.allSpaces");
  const reachSummary = namespace
    ? `${namespace.name} · ${draft.space ? (space?.name ?? t("web.account.tokens.fresh.unavailable")) : allSpaces}`
    : t("web.account.tokens.fresh.unavailable");
  const message =
    dialog.error ??
    (allowed ? undefined : t("web.account.tokens.form.reviewPolicy"));
  const update = (patch: Partial<TokenDraft>) => {
    setDraft((current) => ({ ...current, ...patch }));
  };
  return (
    <ActionDialog
      backLabel={t("web.account.tokens.form.backLabel")}
      appearance="form"
      title={t("web.account.tokens.newToken")}
      phone={phone}
      full
      onClose={onClose}
      actions={
        <>
          <Button size="page-action" variant="ghost" onClick={onClose}>
            {t("web.account.tokens.form.cancel")}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            size="page-action"
            loading={dialog.busy}
            disabled={!allowed}
          >
            {t(
              dialog.needsFreshSignIn
                ? "web.account.tokens.form.continueToSignIn"
                : "web.account.tokens.form.createToken",
            )}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className={styles.form}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          if (!allowed || dialog.busy) return;
          const name = draft.name.trim();
          if (!name) {
            setNameMissing(true);
            return;
          }
          onSubmit({ ...draft, name });
        }}
      >
        {message && (
          <Notice tone="warning" role="alert">
            {message}
          </Notice>
        )}
        <Field invalid={nameMissing}>
          <FieldLabel>{t("web.account.tokens.facts.name")}</FieldLabel>
          <Input
            dir="auto"
            required
            placeholder={t("web.account.tokens.form.namePlaceholder")}
            autoComplete="off"
            value={draft.name}
            onValueChange={(name) => {
              update({ name });
              setNameMissing(false);
            }}
          />
          {nameMissing && (
            <FieldError match>
              {t("web.account.tokens.form.nameMissing")}
            </FieldError>
          )}
        </Field>
        <p className={styles.reachSummary} data-token-reach="">
          <bdi>{reachSummary}</bdi>
        </p>
        {namespace && (
          <>
            <Field>
              <FieldLabel id={scopeId} render={<span />}>
                {t("web.account.tokens.facts.can")}
              </FieldLabel>
              <RadioGroup
                aria-labelledby={scopeId}
                variant="cards"
                value={draft.scope}
                onValueChange={(next) => {
                  if (next === "read" || (next === "write" && !restriction))
                    update({ scope: next });
                }}
              >
                <RadioOption
                  value="read"
                  label={t("web.account.tokens.access.read")}
                  description={
                    restriction ?? t("web.account.tokens.form.readDescription")
                  }
                />
                {!restriction && (
                  <RadioOption
                    value="write"
                    label={t("web.account.tokens.access.write")}
                    description={t("web.account.tokens.form.writeDescription")}
                  />
                )}
              </RadioGroup>
            </Field>
            <Field>
              <FieldLabel>
                {t("web.account.tokens.form.expiresAfter")}
              </FieldLabel>
              <Choice
                label={t("web.account.tokens.form.expiresAfter")}
                value={draft.expiry}
                choices={namespace.expiries.map(({ id, label }) => ({
                  value: id,
                  label,
                }))}
                onChange={(id) => {
                  update({ expiry: id });
                }}
              />
            </Field>
            {namespace.requiresApproval && (
              <p className={styles.context}>
                {t.rich("web.account.tokens.form.requiresApproval", {
                  name: () => <bdi>{namespace.name}</bdi>,
                })}
              </p>
            )}
          </>
        )}
        <Disclosure defaultOpen={!allowed || undefined}>
          <DisclosureTrigger variant="detail">
            {t("web.account.tokens.form.organizationAndSpaces")}
          </DisclosureTrigger>
          <DisclosurePanel>
            <div className={styles.scopeFields}>
              <Field>
                <FieldLabel>{t("web.account.tokens.facts.actsIn")}</FieldLabel>
                <Choice
                  label={t("web.account.tokens.facts.actsIn")}
                  value={draft.namespace}
                  choices={namespaces.map(({ id, name }) => ({
                    value: id,
                    label: name,
                  }))}
                  onChange={(id) => {
                    const selection = namespaces.find(
                      (record) => record.id === id,
                    );
                    if (!selection || id === draft.namespace) return;
                    update({
                      namespace: id,
                      space: "",
                      expiry: selection.expiries.some(
                        (item) => item.id === draft.expiry,
                      )
                        ? draft.expiry
                        : "",
                      scope: selection.readOnlyReason ? "read" : draft.scope,
                    });
                  }}
                />
              </Field>
              {namespace && (
                <Field>
                  <FieldLabel>{t("web.account.tokens.facts.space")}</FieldLabel>
                  <Choice
                    label={t("web.account.tokens.facts.space")}
                    value={draft.space}
                    choices={[
                      { value: "", label: allSpaces },
                      ...namespace.spaces.map(({ id, name }) => ({
                        value: id,
                        label: name,
                      })),
                    ]}
                    onChange={(id) => {
                      update({
                        space: id,
                        scope: namespace.spaces.find((item) => item.id === id)
                          ?.readOnlyReason
                          ? "read"
                          : draft.scope,
                      });
                    }}
                  />
                </Field>
              )}
            </div>
          </DisclosurePanel>
        </Disclosure>
      </form>
    </ActionDialog>
  );
}

export function TokenFreshSignIn({
  dialog,
  namespaces,
  phone,
  onClose,
  onContinue,
}: {
  dialog: Extract<TokenDialog, { kind: "fresh" | "verify" }>;
  namespaces: readonly TokenNamespace[];
  phone: boolean;
  onClose: () => void;
  onContinue: (draft: TokenDraft, code?: string) => void;
}) {
  const t = useTranslations();
  const { draft } = dialog;
  const { namespace, space, expiry, allowed } = tokenDraftPolicy(
    draft,
    namespaces,
  );
  const [code, setCode] = useState("");
  const [errorCode, setErrorCode] = useState("");
  const verify = dialog.kind === "verify";
  const blocked =
    !allowed || (verify && (code.trim().length === 0 || dialog.busy));
  const formId = useId();
  const unavailable = t("web.account.tokens.fresh.unavailable");
  const facts = [
    { label: t("web.account.tokens.facts.name"), value: draft.name },
    {
      label: t("web.account.tokens.facts.actsIn"),
      value: namespace?.name ?? unavailable,
    },
    {
      label: t("web.account.tokens.facts.space"),
      value: draft.space
        ? (space?.name ?? unavailable)
        : t("web.account.tokens.form.allSpaces"),
    },
    {
      label: t("web.account.tokens.facts.can"),
      value: t(
        draft.scope === "read"
          ? "web.account.tokens.access.read"
          : "web.account.tokens.access.write",
      ),
    },
    {
      label: t("web.account.tokens.facts.expires"),
      value: expiry?.dateLabel ?? unavailable,
    },
  ];

  return (
    <ActionDialog
      backLabel={t("web.account.tokens.form.backLabel")}
      appearance="form"
      phone={phone}
      full
      title={t(
        verify
          ? "web.account.tokens.fresh.verifyTitle"
          : "web.account.tokens.fresh.title",
      )}
      description={t(
        verify
          ? "web.account.tokens.fresh.verifyDescription"
          : "web.account.tokens.fresh.description",
      )}
      onClose={onClose}
      actions={
        <>
          <Button size="page-action" variant="ghost" onClick={onClose}>
            {t("web.account.tokens.fresh.backToForm")}
          </Button>
          <Button
            size="page-action"
            type="submit"
            form={formId}
            variant="primary"
            disabled={blocked}
          >
            {t(
              verify
                ? "web.account.tokens.fresh.verifySubmit"
                : dialog.needsSecondStep
                  ? "web.account.tokens.fresh.secondStepSubmit"
                  : "web.account.tokens.fresh.submit",
            )}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className={styles.form}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          if (blocked) return;
          setErrorCode(code);
          onContinue(draft, verify ? code : undefined);
        }}
      >
        {!allowed && (
          <Notice tone="warning" role="alert">
            {t("web.account.tokens.form.reviewPolicy")}
          </Notice>
        )}
        <FactList facts={facts} variant="credential" valueStyle="plain" />
        {verify && allowed && (
          <div className={styles.verificationField}>
            <AccountTextField
              name="code"
              label={t("web.account.tokens.fresh.codeLabel")}
              value={code}
              autoComplete="one-time-code"
              readOnly={dialog.busy}
              hint={dialog.codeRule}
              error={errorCode === code ? dialog.error : undefined}
              onChange={setCode}
            />
          </div>
        )}
      </form>
    </ActionDialog>
  );
}

export function TokenReference({
  actorExample,
  phone,
  onClose,
}: {
  actorExample: string;
  phone: boolean;
  onClose: () => void;
}) {
  const t = useTranslations();
  return (
    <ActionDialog
      backLabel={t("web.account.tokens.form.backLabel")}
      appearance="form"
      title={t("web.account.tokens.reference.link")}
      phone={phone}
      onClose={onClose}
    >
      <div className={styles.form}>
        <p>{t("web.account.tokens.reference.intro")}</p>
        <FactList
          variant="credential"
          valueStyle="plain"
          facts={[
            {
              label: t("web.account.tokens.access.read"),
              value: t("web.account.tokens.reference.read"),
            },
            {
              label: t("web.account.tokens.access.write"),
              value: t("web.account.tokens.reference.write"),
            },
          ]}
        />
        <p>{t("web.account.tokens.reference.limit")}</p>
        <p>
          {t.rich("web.account.tokens.reference.example", {
            example: () => (
              <strong>
                <bdi>{actorExample}</bdi>
              </strong>
            ),
          })}
        </p>
      </div>
    </ActionDialog>
  );
}
