"use client";

import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import { useId, useState, type ReactNode } from "react";
import { ActionDialog, Choice } from "../../../../shell/dialog-parts";
import { AccountTextField } from "../sign-up/account-parts";
import {
  accessLabel,
  tokenDraftPolicy,
  type TokenDialog,
  type TokenDraft,
  type TokenNamespace,
} from "./token-model";
import styles from "./tokens-view.module.css";

function Actions({
  phone,
  accept,
  cancel,
}: {
  phone: boolean;
  accept: ReactNode;
  cancel?: ReactNode;
}) {
  return phone ? (
    <>
      {accept}
      {cancel}
    </>
  ) : (
    <>
      {cancel}
      {accept}
    </>
  );
}

const allSpaces = "All your spaces";
const reviewPolicy =
  "The rules for this token changed. Review its namespace, space, access, and expiry.";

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
  const formId = useId();
  const scopeId = useId();
  const [draft, setDraft] = useState(dialog.draft);
  const [nameMissing, setNameMissing] = useState(false);
  const { namespace, restriction, allowed } = tokenDraftPolicy(
    draft,
    namespaces,
  );
  const message = dialog.error ?? (allowed ? undefined : reviewPolicy);
  const update = (patch: Partial<TokenDraft>) => {
    setDraft((current) => ({ ...current, ...patch }));
  };
  return (
    <ActionDialog
      backLabel="Back to Tokens"
      appearance="form"
      title="New token"
      phone={phone}
      full
      onClose={onClose}
      actions={
        <Actions
          phone={phone}
          accept={
            <Button
              type="submit"
              form={formId}
              variant="primary"
              size="page-action"
              loading={dialog.busy}
              disabled={!allowed}
            >
              {dialog.needsFreshSignIn ? "Continue to sign in" : "Create token"}
            </Button>
          }
          cancel={
            <Button size="page-action" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
          }
        />
      }
    >
      <form
        id={formId}
        className={styles.form}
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
          <FieldLabel>Name</FieldLabel>
          <Input
            required
            placeholder="weekly-report"
            autoComplete="off"
            value={draft.name}
            onValueChange={(name) => {
              update({ name });
              setNameMissing(false);
            }}
          />
          {nameMissing && (
            <FieldError match>Enter a name for this token.</FieldError>
          )}
        </Field>
        <Field>
          <FieldLabel>Acts in</FieldLabel>
          <Choice
            label="Acts in"
            value={draft.namespace}
            choices={namespaces.map(({ id, name }) => ({
              value: id,
              label: name,
            }))}
            onChange={(id) => {
              const selection = namespaces.find((record) => record.id === id);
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
          <>
            <Field>
              <FieldLabel>Space</FieldLabel>
              <Choice
                label="Space"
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
            <Field>
              <FieldLabel id={scopeId} render={<span />}>
                Can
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
                  label="Read"
                  description={
                    restriction ??
                    "Read what you can in the chosen space or account."
                  }
                />
                {!restriction && (
                  <RadioOption
                    value="write"
                    label="Read and write"
                    description="Also do the work, make decisions and comment as you can."
                  />
                )}
              </RadioGroup>
            </Field>
            <Field>
              <FieldLabel>Expires after</FieldLabel>
              <Choice
                label="Expires after"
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
                This token will wait for a {namespace.name} admin’s OK.
              </p>
            )}
          </>
        )}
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
  const facts = [
    { label: "Name", value: draft.name },
    { label: "Acts in", value: namespace?.name ?? "Unavailable" },
    {
      label: "Space",
      value: draft.space ? (space?.name ?? "Unavailable") : allSpaces,
    },
    { label: "Can", value: accessLabel(draft.scope) },
    { label: "Expires", value: expiry?.dateLabel ?? "Unavailable" },
  ];

  return (
    <ActionDialog
      backLabel="Back to Tokens"
      appearance="form"
      phone={phone}
      full
      title={verify ? "Verify your sign-in" : "Sign in again"}
      description={
        verify
          ? "Enter the code from your authenticator app to create this token."
          : "Confirm it’s you before creating this token."
      }
      onClose={onClose}
      actions={
        <Actions
          phone={phone}
          accept={
            <Button
              size="page-action"
              type="submit"
              form={formId}
              variant="primary"
              disabled={blocked}
            >
              {verify
                ? "Verify and create token"
                : dialog.needsSecondStep
                  ? "Continue to second step"
                  : "Sign in and create token"}
            </Button>
          }
          cancel={
            <Button size="page-action" variant="ghost" onClick={onClose}>
              Back to new token
            </Button>
          }
        />
      }
    >
      <form
        id={formId}
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          if (blocked) return;
          setErrorCode(code);
          onContinue(draft, verify ? code : undefined);
        }}
      >
        {!allowed && (
          <Notice tone="warning" role="alert">
            {reviewPolicy}
          </Notice>
        )}
        <FactList facts={facts} variant="credential" valueStyle="plain" />
        {verify && allowed && (
          <div className={styles.verificationField}>
            <AccountTextField
              name="code"
              label="Authenticator code"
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
  return (
    <ActionDialog
      backLabel="Back to Tokens"
      appearance="form"
      title="What a token can read and write"
      phone={phone}
      onClose={onClose}
    >
      <div className={styles.form}>
        <p>
          A token acts in your personal namespace or one org you're in. You can
          limit it to one space you’re in.
        </p>
        <FactList
          variant="credential"
          valueStyle="plain"
          facts={[
            { label: "Read", value: "Read what you can where the token acts." },
            {
              label: "Read and write",
              value: "Also do the work, make decisions and comment as you can.",
            },
          ]}
        />
        <p>
          To change members, settings, agents, tokens or webhooks, or to export,
          use your own sign-in.
        </p>
        <p>
          Each write and decision names you and the token, for example{" "}
          <strong>{actorExample}</strong>.
        </p>
      </div>
    </ActionDialog>
  );
}
