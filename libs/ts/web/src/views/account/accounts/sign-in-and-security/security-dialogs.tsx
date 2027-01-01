"use client";

import { useTranslations } from "#translator";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";

import { Button } from "@lorebay/ui/button";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "@lorebay/ui/confirm-dialog";
import { ConsequenceList } from "@lorebay/ui/consequence-list";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { ProviderMark } from "@lorebay/ui/provider-mark";
import { SecretOnceField } from "@lorebay/ui/secret-once-field";
import { useId, useState } from "react";
import { ActionDialog, EmailAddress } from "../../../../shell/dialog-parts";
import {
  AccountPasswordField,
  AccountTextField,
} from "../sign-up/account-parts";
import {
  securityMethodKey,
  securityMethodLabel,
  type CodeFeedback,
  type SecurityDialog,
  type SecuritySubmission,
} from "./security-model";
import { AuthenticatorSetupView } from "./authenticator-setup";
import styles from "./security-view.module.css";

export {
  AuthenticatorSetupView,
  type AuthenticatorSetupViewProps,
} from "./authenticator-setup";

function AuthenticatorField({
  label,
  value,
  verification,
  codeRule,
  phone,
  onEdit,
}: {
  label: string;
  value: string;
  verification?: CodeFeedback;
  codeRule?: string;
  phone: boolean;
  onEdit: (next: string) => void;
}) {
  const t = useTranslations();
  const status = verification?.status;
  const locked = status === "locked";
  const busy = status === "verifying";
  return (
    <div className={styles.codeField} data-phone={phone || undefined}>
      <AccountTextField
        name="code"
        label={label}
        value={value}
        hint={codeRule}
        error={
          status === "wrong" || status === "other"
            ? (verification?.message ?? t("web.account.security.code.wrong"))
            : undefined
        }
        autoComplete="one-time-code"
        readOnly={busy || locked}
        onChange={onEdit}
      />
      {(busy || locked) && (
        <p role="status">
          {verification?.message ??
            t(
              busy
                ? "web.account.security.code.verifying"
                : "web.account.security.code.lockedLater",
            )}
        </p>
      )}
    </div>
  );
}

function useVerificationCode(verification?: CodeFeedback) {
  const [code, setCode] = useState(verification?.value ?? "");
  if (verification?.status === "locked" && code !== "") setCode("");
  return [code, setCode] as const;
}

function ManageCodes({
  presence,
  dialog,
  phone,
  organizations,
  onClose,
  onSubmit,
}: {
  presence: ConfirmationPresence;
  dialog: Extract<SecurityDialog, { kind: "remove" | "new" }>;
  phone: boolean;
  organizations: readonly string[];
  onClose: () => void;
  onSubmit: (action: SecuritySubmission) => void;
}) {
  const t = useTranslations();
  const [code, setCode] = useVerificationCode(dialog.verification);
  const removing = dialog.kind === "remove";
  const verification =
    (dialog.verification?.status === "wrong" ||
      dialog.verification?.status === "other") &&
    dialog.verification.value !== code
      ? undefined
      : dialog.verification;
  return (
    <ConfirmDialog
      {...presence}
      presentation={phone ? "sheet" : "dialog"}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action") onClose();
      }}
      title={t(
        removing
          ? "web.account.security.manageCodes.removeTitle"
          : "web.account.security.manageCodes.newTitle",
      )}
      description={t(
        removing
          ? "web.account.security.manageCodes.removeDescription"
          : "web.account.security.manageCodes.newDescription",
      )}
      consequences={
        removing &&
        organizations.length > 0 && (
          <ConsequenceList
            variant="counts"
            summary={t("web.account.security.manageCodes.removeSummary")}
            items={organizations.map((org) => ({ id: org, content: org }))}
          />
        )
      }
      variant="required-reason"
      reason={
        <AuthenticatorField
          label={t("web.account.security.code.label")}
          value={code}
          verification={verification}
          codeRule={dialog.codeRule}
          phone={phone}
          onEdit={setCode}
        />
      }
      reasonFilled={code.trim().length > 0}
      keepOnOutsidePress={code.length > 0}
      confirmLoading={verification?.status === "verifying"}
      confirmDisabled={
        verification?.status === "verifying" ||
        verification?.status === "locked"
      }
      blockedLabel={
        verification?.status === "locked"
          ? undefined
          : t("web.account.security.code.enter")
      }
      tone="danger"
      cancelLabel={t(
        dialog.unconfirmed
          ? "web.account.security.manageCodes.close"
          : removing
            ? "web.account.security.manageCodes.keepTwoStep"
            : "web.account.security.manageCodes.keepExisting",
      )}
      confirmLabel={t(
        removing
          ? "web.account.security.manageCodes.removeConfirm"
          : "web.account.security.manageCodes.newConfirm",
      )}
      onConfirm={() => {
        onSubmit({ kind: dialog.kind, code });
      }}
    />
  );
}

function PasswordDialog({
  dialog,
  phone,
  onClose,
  onSubmit,
}: {
  dialog: Extract<SecurityDialog, { kind: "password" }>;
  phone: boolean;
  onClose: () => void;
  onSubmit: (action: SecuritySubmission) => void;
}) {
  const t = useTranslations();
  const form = useId();
  const [password, setPassword] = useState(dialog.initialPassword ?? "");
  const [edited, setEdited] = useState(false);
  const [missing, setMissing] = useState(false);
  return (
    <ActionDialog
      backLabel={t("web.account.security.setup.backLabel")}
      appearance="form"
      phone={phone}
      title={t(
        dialog.isNew
          ? "web.account.security.password.setTitle"
          : "web.account.security.password.changeTitle",
      )}
      description={t("web.account.security.password.description")}
      onClose={onClose}
      actions={
        <>
          <Button size="page-action" variant="ghost" onClick={onClose}>
            {t("web.account.security.password.keepCurrent")}
          </Button>
          <Button
            type="submit"
            form={form}
            variant="primary"
            size="page-action"
            loading={dialog.busy}
          >
            {t(
              dialog.isNew
                ? "web.account.security.password.setConfirm"
                : "web.account.security.password.changeTitle",
            )}
          </Button>
        </>
      }
    >
      <form
        id={form}
        className={styles.form}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          if (!dialog.busy) {
            const livePassword = new FormData(event.currentTarget).get(
              "password",
            );
            const value =
              typeof livePassword === "string" ? livePassword : password;
            if (!value) {
              setMissing(true);
              event.currentTarget
                .querySelector<HTMLInputElement>("input")
                ?.focus();
              return;
            }
            setMissing(false);
            setPassword(value);
            setEdited(false);
            onSubmit({ kind: "password", password: value });
          }
        }}
      >
        <AccountPasswordField
          label={t("web.account.security.password.newPassword")}
          required
          autoComplete="new-password"
          value={password}
          hint={dialog.passwordRule}
          hintHidden={!edited && dialog.errorIsRule}
          error={
            missing
              ? t("web.account.validation.passwordMissing")
              : edited
                ? undefined
                : dialog.error
          }
          onChange={(next) => {
            setPassword(next);
            setEdited(true);
            setMissing(false);
          }}
        />
      </form>
    </ActionDialog>
  );
}

function FreshDialog({
  dialog,
  phone,
  onClose,
  onSubmit,
}: {
  dialog: Extract<SecurityDialog, { kind: "fresh" }>;
  phone: boolean;
  onClose: () => void;
  onSubmit: (action: SecuritySubmission) => void;
}) {
  const t = useTranslations();
  const form = useId();
  const initialMethod = dialog.methods[0]?.method;
  const [selectedMethod, setMethod] = useState(
    initialMethod && securityMethodKey(initialMethod),
  );
  const [password, setPassword] = useState("");
  const [code, setCode] = useVerificationCode(dialog.verification);
  const [hiddenError, setHiddenError] = useState<typeof dialog.error>();
  const second = dialog.step === "code";
  const choice =
    dialog.methods.find(
      ({ method }) => securityMethodKey(method) === selectedMethod,
    ) ?? dialog.methods[0];
  const method = choice?.method;
  const methodKey = method && securityMethodKey(method);
  const error =
    dialog.error !== hiddenError &&
    dialog.error &&
    securityMethodKey(dialog.error.method) === methodKey
      ? dialog.error.message
      : undefined;
  const description = dialog.ended
    ? dialog.change.kind === "setup"
      ? t("web.account.security.fresh.endedSetup")
      : t.rich("web.account.security.fresh.endedSummary", {
          summary: () => <bdi>{dialog.summary}</bdi>,
        })
    : t("web.account.security.fresh.description");
  const feedback =
    (dialog.verification?.status === "wrong" ||
      dialog.verification?.status === "other") &&
    dialog.verification.value !== code
      ? undefined
      : dialog.verification;
  const blocked = second
    ? code.trim().length === 0 ||
      feedback?.status === "locked" ||
      feedback?.status === "verifying"
    : method === undefined;
  return (
    <ActionDialog
      backLabel={t("web.account.security.setup.backLabel")}
      appearance="form"
      title={t(
        second
          ? "web.account.security.fresh.codeTitle"
          : "web.account.security.fresh.title",
      )}
      description={description}
      phone={phone}
      onClose={onClose}
      actions={
        <>
          <Button size="page-action" variant="ghost" onClick={onClose}>
            {t("web.account.security.fresh.cancel")}
          </Button>
          <Button
            type="submit"
            form={form}
            variant="primary"
            size="page-action"
            disabled={blocked}
          >
            {!second && method && method.kind !== "password"
              ? t.rich("web.account.security.fresh.continueWith", {
                  name: () => <bdi>{securityMethodLabel(method, t)}</bdi>,
                })
              : t("web.account.security.fresh.continue")}
          </Button>
        </>
      }
    >
      <form
        id={form}
        className={styles.form}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          if (blocked) return;
          if (second) onSubmit({ kind: "fresh-code", code });
          else if (method) {
            setHiddenError(undefined);
            if (method.kind === "password")
              onSubmit({ kind: "fresh-password", password });
            else
              onSubmit({
                kind: "fresh-provider",
                provider: method.provider.id,
              });
          }
        }}
      >
        <ConsequenceList
          rows={[
            {
              id: "change",
              label: t("web.account.security.fresh.changeLabel"),
              content: dialog.summary,
            },
          ]}
        />
        {!second && dialog.methods.length > 1 && (
          <fieldset className={styles.methods} data-phone={phone || undefined}>
            <legend>{t("web.account.security.fresh.wayLegend")}</legend>
            {dialog.methods.map(({ method: choice }) => (
              <Button
                key={securityMethodKey(choice)}
                size="page-action"
                aria-pressed={methodKey === securityMethodKey(choice)}
                onClick={() => {
                  if (methodKey === securityMethodKey(choice)) return;
                  setMethod(securityMethodKey(choice));
                  setHiddenError(dialog.error);
                }}
              >
                <span className={styles.methodChoice}>
                  <ProviderMark method={choice} decorative size="sm" />
                  {securityMethodLabel(choice, t)}
                </span>
              </Button>
            ))}
          </fieldset>
        )}
        {second ? (
          <AuthenticatorField
            label={t("web.account.security.code.label")}
            value={code}
            verification={feedback}
            codeRule={dialog.codeRule}
            phone={phone}
            onEdit={setCode}
          />
        ) : choice?.method.kind === "password" ? (
          <AccountPasswordField
            label={t("web.account.security.fresh.passwordLabel")}
            required
            autoComplete="current-password"
            value={password}
            hint={<EmailAddress address={choice.address} />}
            error={error}
            onChange={(next) => {
              setPassword(next);
              setHiddenError(dialog.error);
            }}
          />
        ) : (
          choice && (
            <>
              <p className={styles.muted}>
                {t.rich("web.account.security.fresh.continueAs", {
                  address: () => <EmailAddress address={choice.address} />,
                })}
              </p>
              {error && (
                <Notice tone="danger" role="alert">
                  {error}
                </Notice>
              )}
            </>
          )
        )}
      </form>
    </ActionDialog>
  );
}

export function SecurityOverlay({
  presence,
  dialog,
  phone,
  tokenCount,
  organizations,
  agentsHref,
  onNavigate,
  onClose,
  onSubmit,
}: {
  presence: ConfirmationPresence;
  dialog: SecurityDialog;
  phone: boolean;
  tokenCount: number;
  organizations: readonly string[];
  agentsHref?: string;
  onNavigate?: (href: string) => void;
  onClose: () => void;
  onSubmit: (action: SecuritySubmission) => void;
}) {
  const t = useTranslations();
  const presentation = phone ? "sheet" : "dialog";
  const busySignOut =
    (dialog.kind === "sign-out" || dialog.kind === "sign-out-browser") &&
    Boolean(dialog.busy);
  const close: NonNullable<ConfirmDialogProps["onOpenChange"]> = (
    open,
    details,
  ) => {
    if (!open && (details.reason === "action" || busySignOut)) {
      details.cancel();
      return;
    }
    if (!open) onClose();
  };
  switch (dialog.kind) {
    case "setup":
      return (
        <AuthenticatorSetupView
          setup={dialog.setup}
          busy={dialog.busy}
          phone={phone}
          onClose={onClose}
          onVerify={(code) => {
            onSubmit({ kind: "setup", code });
          }}
        />
      );
    case "setup-done":
      return (
        <ActionDialog
          className={styles.setupDialog}
          backLabel={t("web.account.security.setup.backLabel")}
          appearance="form"
          hideClose
          title={t("web.account.security.setup.doneTitle")}
          description={t("web.account.security.setup.doneLead")}
          children={null}
          phone={phone}
          onClose={() => {
            onSubmit({ kind: "setup-done" });
          }}
          actions={
            <Button
              variant="primary"
              size="page-action"
              onClick={() => {
                onSubmit({ kind: "setup-done" });
              }}
            >
              {t("web.account.security.setup.done")}
            </Button>
          }
        />
      );
    case "backup":
      return (
        <SecretOnceField
          variant="backup-codes"
          stage={dialog.stage}
          presentation={presentation}
          secret={dialog.codes}
          onDismiss={(id) => {
            onSubmit({ kind: "backup-saved", id });
          }}
        />
      );
    case "remove":
    case "new":
      return (
        <ManageCodes
          presence={presence}
          dialog={dialog}
          phone={phone}
          organizations={organizations}
          onClose={onClose}
          onSubmit={onSubmit}
        />
      );
    case "password":
      return (
        <PasswordDialog
          dialog={dialog}
          phone={phone}
          onClose={onClose}
          onSubmit={onSubmit}
        />
      );
    case "fresh":
      return (
        <FreshDialog
          dialog={dialog}
          phone={phone}
          onClose={onClose}
          onSubmit={onSubmit}
        />
      );
    case "sign-out":
      return (
        <ConfirmDialog
          {...presence}
          presentation={presentation}
          dismissible={!dialog.busy}
          onOpenChange={close}
          tone="danger"
          title={t("web.account.security.signOut.title")}
          description={
            <>
              {t("web.account.security.sessions.everyOtherBrowser", {
                count: tokenCount,
              })}{" "}
              {t("web.account.security.sessions.agentsStayConnected")}
              {agentsHref && (
                <>
                  {" "}
                  <Link
                    href={agentsHref}
                    onClick={(event) => {
                      if (
                        event.metaKey ||
                        event.ctrlKey ||
                        event.shiftKey ||
                        event.altKey ||
                        !onNavigate
                      )
                        return;
                      event.preventDefault();
                      onNavigate(agentsHref);
                    }}
                  >
                    {t("web.account.security.sessions.myAgents")}
                  </Link>
                </>
              )}
            </>
          }
          consequences={
            dialog.error ? (
              <Notice tone="danger" role="alert">
                {dialog.error}
              </Notice>
            ) : undefined
          }
          confirmLoading={dialog.busy || undefined}
          confirmLoadingLabel={t("web.account.security.signOut.signingOut")}
          cancelLabel={t("web.account.security.signOut.cancel")}
          confirmLabel={t("web.account.security.signOut.confirm")}
          onConfirm={() => {
            onSubmit({ kind: "sign-out" });
          }}
        />
      );
    case "sign-out-browser":
      return (
        <ConfirmDialog
          {...presence}
          presentation={presentation}
          dismissible={!dialog.busy}
          onOpenChange={close}
          tone="danger"
          title={t.rich("web.account.security.signOut.browserTitle", {
            name: () => <bdi>{dialog.session.name}</bdi>,
          })}
          description={
            <>
              {t("web.account.security.signOut.browserDescription")}{" "}
              {t("web.account.security.sessions.signedInAt", {
                date: dialog.session.lastSignIn,
              })}{" "}
              {t("web.account.security.sessions.agentsStayConnected")}
            </>
          }
          consequences={
            <>
              <ConsequenceList
                className={styles.signOutConsequences}
                rows={[
                  {
                    id: "current",
                    label: t("web.account.security.signOut.thisBrowser"),
                    content: t("web.account.security.signOut.staysSignedIn"),
                  },
                  {
                    id: "other",
                    label: t("web.account.security.signOut.otherBrowsersCli"),
                    content: t("web.account.security.signOut.staySignedIn"),
                  },
                ]}
              />
              {dialog.error && (
                <Notice tone="danger" role="alert">
                  {dialog.error}
                </Notice>
              )}
            </>
          }
          confirmLoading={dialog.busy || undefined}
          confirmLoadingLabel={t("web.account.security.signOut.signingOut")}
          cancelLabel={t("web.account.security.signOut.keepSignedIn")}
          confirmLabel={t("web.account.security.signOut.confirmBrowser")}
          onConfirm={() => {
            onSubmit({ kind: "sign-out-browser", id: dialog.session.id });
          }}
        />
      );
    case "provider": {
      const { id, name } = dialog.provider;
      const submit = () => {
        onSubmit({
          kind: "provider",
          change: dialog.change,
          provider: id,
        });
      };
      if (dialog.change === "unlink")
        return (
          <ConfirmDialog
            {...presence}
            presentation={presentation}
            onOpenChange={close}
            tone="danger"
            title={t.rich("web.account.security.provider.unlinkTitle", {
              name: () => <bdi>{name}</bdi>,
            })}
            description={
              dialog.address
                ? t.rich("web.account.security.provider.unlinkDescriptionAs", {
                    name: () => <bdi>{name}</bdi>,
                    address: () => (
                      <bdi className={styles.unlinkAddress}>
                        {dialog.address}
                      </bdi>
                    ),
                  })
                : t.rich("web.account.security.provider.unlinkDescription", {
                    name: () => <bdi>{name}</bdi>,
                  })
            }
            cancelLabel={t.rich("web.account.security.provider.keepLinked", {
              name: () => <bdi>{name}</bdi>,
            })}
            confirmLabel={t.rich(
              "web.account.security.provider.unlinkConfirm",
              {
                name: () => <bdi>{name}</bdi>,
              },
            )}
            onConfirm={submit}
          />
        );
      return (
        <ActionDialog
          backLabel={t("web.account.security.setup.backLabel")}
          appearance="form"
          phone={phone}
          onClose={onClose}
          title={t.rich("web.account.security.provider.linkTitle", {
            name: () => <bdi>{name}</bdi>,
          })}
          description={t.rich("web.account.security.provider.linkDescription", {
            name: () => <bdi>{name}</bdi>,
            brand: t("brand"),
          })}
          actions={
            <>
              <Button size="page-action" variant="ghost" onClick={onClose}>
                {t("web.account.security.setup.cancel")}
              </Button>
              <Button size="page-action" variant="primary" onClick={submit}>
                {t.rich(
                  dialog.refused
                    ? "web.account.security.provider.tryAgainWith"
                    : "web.account.security.provider.continueWith",
                  { name: () => <bdi>{name}</bdi> },
                )}
              </Button>
            </>
          }
        >
          {dialog.refused && (
            <Notice tone="danger" role="alert">
              {t.rich("web.account.security.provider.refused", {
                name: () => <bdi>{name}</bdi>,
              })}
            </Notice>
          )}
        </ActionDialog>
      );
    }
  }
}
