"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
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
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { PasswordStep } from "@lorebay/ui/step-up-gate";
import { useId, useState } from "react";
import { ActionDialog, Choice } from "../../../../shell/dialog-parts";
import {
  isValidTokenName,
  TOKEN_EXPIRIES,
  TOKEN_NAME_MAX_LENGTH,
  tokenDraftPolicy,
  tokenReach,
  type TokenDialog,
  type TokenDraft,
  type TokenExpiry,
  type TokenNamespace,
  type TokenProofOptions,
  type TokenRecord,
  type TokenState,
} from "./token-model";
import styles from "./tokens-view.module.css";

function expiryLabel(t: Translate, expiry: TokenExpiry): string {
  switch (expiry) {
    case "7d":
      return t("web.account.tokens.expiry.d7");
    case "30d":
      return t("web.account.tokens.expiry.d30");
    case "90d":
      return t("web.account.tokens.expiry.d90");
    case "365d":
      return t("web.account.tokens.expiry.d365");
  }
}

export function formatTokenSummary(
  t: Translate,
  draft: TokenDraft,
  namespaces: readonly TokenNamespace[],
  mode: "proof" | "receipt",
): string {
  const { namespace, space } = tokenDraftPolicy(draft, namespaces);
  const organization =
    namespace?.name ?? t("web.account.tokens.fresh.unavailable");
  const scope = space
    ? t("web.account.tokens.summary.oneSpace", { space: space.name })
    : t("web.account.tokens.summary.allSpaces");
  const duration = expiryLabel(t, draft.expires);
  if (mode === "receipt") {
    return t(
      draft.can === "read"
        ? "web.account.tokens.summary.receiptRead"
        : "web.account.tokens.summary.receiptWrite",
      { scope, organization, duration },
    );
  }
  return t(
    draft.can === "read"
      ? "web.account.tokens.summary.proofRead"
      : "web.account.tokens.summary.proofWrite",
    { scope, organization, duration },
  );
}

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
  const [draft, setDraft] = useState(dialog.draft);
  const [nameTouched, setNameTouched] = useState(false);
  const { namespace, space, readOnly, readOnlyReason, effectiveCan, allowed } =
    tokenDraftPolicy(draft, namespaces);
  const trimmedName = draft.name.trim();
  const nameValid = isValidTokenName(trimmedName);
  const showNameError = nameTouched && !nameValid;
  const allSpaces = t("web.account.tokens.form.allSpaces");
  const scopeSummary = namespace
    ? space
      ? t("web.account.tokens.form.scopeOneSpace", {
          space: space.name,
          org: namespace.name,
        })
      : t("web.account.tokens.form.scopeAllSpaces", { org: namespace.name })
    : t("web.account.tokens.fresh.unavailable");

  const update = (patch: Partial<TokenDraft>) => {
    setDraft((current) => ({ ...current, ...patch }));
  };

  const canCreate = allowed && nameValid && !dialog.busy;

  return (
    <ActionDialog
      backLabel={t("web.account.tokens.form.backLabel")}
      appearance="form"
      className={styles.dialogCard}
      title={t("web.account.tokens.newToken")}
      phone={phone}
      hideClose
      hideDefaultDone
      onClose={() => {
        if (!dialog.busy) onClose();
      }}
      actions={
        <>
          <Button
            size="answer"
            variant="ghost"
            disabled={dialog.busy}
            onClick={onClose}
          >
            {t("web.account.tokens.form.cancel")}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            size="answer"
            loading={dialog.busy}
            disabled={!canCreate}
          >
            {t("web.account.tokens.form.createToken")}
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
          if (dialog.busy) return;
          if (!nameValid) {
            setNameTouched(true);
            return;
          }
          if (!allowed) return;
          onSubmit({ ...draft, name: trimmedName, can: effectiveCan });
        }}
      >
        {dialog.error && (
          <Notice tone="warning" role="alert">
            {dialog.error}
          </Notice>
        )}
        <Field className={styles.nameField} invalid={showNameError}>
          <FieldLabel>{t("web.account.tokens.facts.name")}</FieldLabel>
          <Input
            dir="auto"
            aria-required="true"
            maxLength={TOKEN_NAME_MAX_LENGTH}
            placeholder={t("web.account.tokens.form.namePlaceholder")}
            autoComplete="off"
            value={draft.name}
            onValueChange={(name) => {
              update({ name });
              if (nameTouched && isValidTokenName(name.trim())) {
                setNameTouched(false);
              }
            }}
          />
          {showNameError && (
            <FieldError match>
              {t(
                trimmedName.length === 0
                  ? "web.account.tokens.form.nameMissing"
                  : "web.account.tokens.form.nameInvalid",
              )}
            </FieldError>
          )}
        </Field>
        {namespace && (
          <>
            <div className={styles.choiceBox}>
              <RadioGroup
                aria-label={t("web.account.tokens.facts.can")}
                variant="rows"
                value={effectiveCan}
                onValueChange={(next) => {
                  if (next === "read" || (next === "read-write" && !readOnly)) {
                    update({ can: next });
                  }
                }}
              >
                <RadioOption
                  value="read"
                  label={t("web.account.tokens.access.read")}
                  description={
                    readOnly
                      ? (readOnlyReason ??
                        t("web.account.tokens.form.readOnlyFallback"))
                      : t("web.account.tokens.form.readDescription")
                  }
                />
                {!readOnly && (
                  <RadioOption
                    value="read-write"
                    label={t("web.account.tokens.access.write")}
                    description={t("web.account.tokens.form.writeDescription")}
                  />
                )}
              </RadioGroup>
            </div>
            <Field>
              <FieldLabel>{t("web.account.tokens.form.endsIn")}</FieldLabel>
              <SegmentedControl
                className={styles.expiryControl}
                aria-label={t("web.account.tokens.form.endsIn")}
                value={draft.expires}
                onValueChange={(next) => {
                  const found = TOKEN_EXPIRIES.find((item) => item === next);
                  if (found) update({ expires: found });
                }}
              >
                {TOKEN_EXPIRIES.map((expiry) => (
                  <SegmentedControlItem key={expiry} value={expiry}>
                    {expiryLabel(t, expiry)}
                  </SegmentedControlItem>
                ))}
              </SegmentedControl>
            </Field>
          </>
        )}
        <Disclosure
          className={styles.scopeDisclosure}
          defaultOpen={!allowed || undefined}
        >
          <DisclosureTrigger variant="detail" className={styles.scopeTrigger}>
            {scopeSummary}
          </DisclosureTrigger>
          <DisclosurePanel>
            <div className={styles.scopeFields}>
              {namespaces.length > 1 && (
                <Field>
                  <FieldLabel>
                    {t("web.account.tokens.facts.actsIn")}
                  </FieldLabel>
                  <Choice
                    label={t("web.account.tokens.facts.actsIn")}
                    value={draft.namespaceId}
                    phone={phone}
                    choices={namespaces.map(({ id, name }) => ({
                      value: id,
                      label: name,
                    }))}
                    onChange={(id) => {
                      const selection = namespaces.find(
                        (record) => record.id === id,
                      );
                      if (!selection || id === draft.namespaceId) return;
                      update({
                        namespaceId: id,
                        spaceId: "",
                        can: selection.readOnly ? "read" : draft.can,
                      });
                    }}
                  />
                </Field>
              )}
              {namespace && (
                <Field>
                  <FieldLabel>{t("web.account.tokens.facts.space")}</FieldLabel>
                  <Choice
                    label={t("web.account.tokens.facts.space")}
                    value={draft.spaceId}
                    phone={phone}
                    choices={[
                      { value: "", label: allSpaces },
                      ...namespace.spaces.map(({ id, name }) => ({
                        value: id,
                        label: name,
                      })),
                    ]}
                    onChange={(id) => {
                      update({
                        spaceId: id,
                        can: namespace.spaces.find((item) => item.id === id)
                          ?.readOnly
                          ? "read"
                          : draft.can,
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

export function tokenStateLabel(t: Translate, state: TokenState): string {
  switch (state) {
    case "active":
      return t("web.account.tokens.states.active");
    case "waiting":
      return t("web.account.tokens.states.waiting");
    case "held":
      return t("web.account.tokens.states.held");
    case "stopped":
      return t("web.account.tokens.states.stopped");
    case "revoked":
      return t("web.account.tokens.states.revoked");
    case "expired":
      return t("web.account.tokens.states.expired");
  }
}

export function TokenProofDialog({
  dialog,
  namespaces,
  phone,
  proof,
  onBack,
  onClose,
  onSubmit,
}: {
  dialog: Extract<TokenDialog, { kind: "proof" }>;
  namespaces: readonly TokenNamespace[];
  phone: boolean;
  proof?: TokenProofOptions;
  onBack: () => void;
  onClose: () => void;
  onSubmit: (draft: TokenDraft, password: string) => void;
}) {
  const t = useTranslations();
  const [password, setPassword] = useState("");
  const summary = formatTokenSummary(t, dialog.draft, namespaces, "proof");
  return (
    <ActionDialog
      backLabel={t("web.account.tokens.form.backLabel")}
      appearance="form"
      className={styles.dialogCard}
      title={t.rich("web.account.tokens.proof.title", {
        name: () => <bdi>{dialog.draft.name}</bdi>,
      })}
      description={<p className={styles.proofSummary}>{summary}</p>}
      phone={phone}
      hideClose
      hideDefaultDone
      onClose={() => {
        if (!dialog.busy) onClose();
      }}
    >
      <PasswordStep
        value={password}
        onValueChange={setPassword}
        onSubmit={() => {
          onSubmit(dialog.draft, password);
        }}
        onBack={() => {
          if (!dialog.busy) onBack();
        }}
        confirmLabel={t("web.account.tokens.form.createToken")}
        blockedLabel={t("web.account.tokens.form.createToken")}
        loadingLabel={t("web.account.tokens.proof.creating")}
        recoveryHref={proof?.recoveryHref}
        googleHref={proof?.googleHref}
        error={dialog.error}
        loading={dialog.busy}
      />
    </ActionDialog>
  );
}

export function TokenDetailDialog({
  token,
  phone,
  canRevoke,
  onClose,
  onRevoke,
}: {
  token: Extract<TokenRecord, { kind: "token" }>;
  phone: boolean;
  canRevoke: boolean;
  onClose: () => void;
  onRevoke: () => void;
}) {
  const t = useTranslations();
  const facts = [
    {
      label: t("web.account.tokens.facts.actsIn"),
      value: tokenReach(token, t("web.account.tokens.unavailableSpace")),
    },
    {
      label: t("web.account.tokens.facts.can"),
      value: t(
        token.can === "read"
          ? "web.account.tokens.access.read"
          : "web.account.tokens.access.write",
      ),
    },
    {
      label: t("web.account.tokens.facts.state"),
      value: tokenStateLabel(t, token.state),
    },
    ...(token.reason
      ? [
          {
            label: t("web.account.tokens.facts.reason"),
            value: <bdi>{token.reason}</bdi>,
          },
        ]
      : []),
    {
      label: t("web.account.tokens.facts.expires"),
      value: <time dateTime={token.expiresAt}>{token.expiresLabel}</time>,
    },
    { label: t("web.account.tokens.facts.lastUsed"), value: token.lastUsed },
    {
      label: t("web.account.tokens.facts.created"),
      value: <time dateTime={token.createdAt}>{token.createdLabel}</time>,
    },
  ];
  return (
    <ActionDialog
      backLabel={t("web.account.tokens.form.backLabel")}
      appearance="form"
      className={styles.dialogCard}
      title={<bdi>{token.name}</bdi>}
      phone={phone}
      hideClose
      hideDefaultDone
      onClose={onClose}
      actions={
        canRevoke ? (
          <>
            <Button size="answer" variant="ghost" onClick={onClose}>
              {t("web.account.tokens.close")}
            </Button>
            <Button size="answer" variant="danger" onClick={onRevoke}>
              {t("web.account.tokens.menu.revoke")}
            </Button>
          </>
        ) : (
          <Button size="answer" variant="ghost" onClick={onClose}>
            {t("web.account.tokens.close")}
          </Button>
        )
      }
    >
      <FactList variant="credential" valueStyle="plain" facts={facts} />
    </ActionDialog>
  );
}

export function TokenReferenceBody({ actorExample }: { actorExample: string }) {
  const t = useTranslations();
  return (
    <div className={styles.referenceBody}>
      <p>{t("web.account.tokens.reference.intro")}</p>
      <dl className={styles.referenceList}>
        <dt>{t("web.account.tokens.access.read")}</dt>
        <dd>{t("web.account.tokens.reference.read")}</dd>
        <dt>{t("web.account.tokens.access.write")}</dt>
        <dd>{t("web.account.tokens.reference.write")}</dd>
      </dl>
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
  );
}
