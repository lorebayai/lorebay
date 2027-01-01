"use client";

import { useTranslations } from "#translator";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";

import { Button } from "@lorebay/ui/button";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "@lorebay/ui/confirm-dialog";
import { ConsequenceList } from "@lorebay/ui/consequence-list";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { OtpInput } from "@lorebay/ui/otp-input";
import { ProviderMark } from "@lorebay/ui/provider-mark";
import { QrCode } from "@lorebay/ui/qr-code";
import { SecretOnceField } from "@lorebay/ui/secret-once-field";
import { CircleAlert, Clock } from "lucide-react";
import { useId, useRef, useState } from "react";
import { ActionDialog, EmailAddress } from "../../../../shell/dialog-parts";
import {
  AccountAlert,
  AccountFocused,
  AccountForm,
  AccountPasswordField,
  AccountTextField,
  type AccountFormControls,
  type AccountNotice,
} from "../sign-up/account-parts";
import { useEarlyCode } from "../use-early-code";
import {
  securityMethodKey,
  securityMethodLabel,
  type AuthenticatorSetup,
  type CodeFeedback,
  type SecurityDialog,
  type SecuritySubmission,
} from "./security-model";
import styles from "./security-view.module.css";

function AuthenticatorField({
  label,
  value,
  verification,
  codeRule,
  codeFormat,
  busy,
  phone,
  describedBy,
  pinError,
  onEdit,
}: {
  label: string;
  value: string;
  verification?: CodeFeedback;
  codeRule?: string;
  codeFormat?: "six-digits";
  busy?: boolean;
  phone: boolean;
  describedBy?: string;
  pinError?: boolean;
  onEdit: (next: string) => void;
}) {
  const t = useTranslations();
  const status = verification?.status;
  const pinned = Boolean(
    pinError && (status === "wrong" || status === "locked"),
  );
  if (codeFormat === "six-digits") {
    return (
      <div className={styles.codeField} data-phone={phone || undefined}>
        <label>{label}</label>
        <OtpInput
          name="code"
          autoComplete="one-time-code"
          aria-label={label}
          aria-describedby={pinned ? describedBy : undefined}
          value={value}
          size={phone ? "phone" : "default"}
          status={
            status === "verifying"
              ? "verifying"
              : status === "locked"
                ? "locked"
                : status === "wrong"
                  ? "wrong"
                  : "idle"
          }
          message={verification?.message}
          hideFeedback={pinned}
          readOnly={busy || status === "verifying" || status === "locked"}
          onValueChange={onEdit}
        />
        {codeRule && <p className={styles.muted}>{codeRule}</p>}
      </div>
    );
  }
  return (
    <div className={styles.codeField} data-phone={phone || undefined}>
      <AccountTextField
        name="code"
        label={label}
        value={value}
        hint={codeRule}
        invalid={pinned && status === "wrong" ? true : undefined}
        aria-describedby={pinned ? describedBy : undefined}
        error={
          !pinned && status === "wrong"
            ? (verification?.message ?? t("web.account.security.code.wrong"))
            : undefined
        }
        autoComplete="one-time-code"
        readOnly={busy || status === "verifying" || status === "locked"}
        onChange={onEdit}
      />
      {(status === "verifying" || (!pinned && status === "locked")) && (
        <p role="status">
          {verification?.message ??
            t(
              status === "verifying"
                ? "web.account.security.code.verifying"
                : "web.account.security.code.locked",
            )}
        </p>
      )}
    </div>
  );
}

export type AuthenticatorSetupViewProps = {
  setup: AuthenticatorSetup;
  phone: boolean;
  recovery?: boolean;
  busy?: boolean;
  notice?: AccountNotice;
  /** Posts the code where the page also works without script. */
  controls?: AccountFormControls;
  backHref?: string;
  onQrOpenChange: (open: boolean) => void;
  onClose: () => void;
  onVerify: (code: string) => void;
};

export function AuthenticatorSetupView({
  setup,
  phone,
  recovery,
  busy,
  notice,
  controls,
  backHref,
  onQrOpenChange,
  onClose,
  onVerify,
}: AuthenticatorSetupViewProps) {
  const t = useTranslations();
  const brand = t("brand");
  const form = useId();
  const errorId = useId();
  const key = useRef<HTMLElement>(null);
  const [code, setCode] = useState(setup.verification?.value ?? "");
  const early = useEarlyCode(setCode);
  const [showManual, setShowManual] = useState(false);
  const feedback =
    setup.verification?.status === "wrong" &&
    setup.verification.value?.trim() !== code.trim()
      ? undefined
      : setup.verification;
  const pinError = !recovery && !controls;
  const pinnedError =
    pinError &&
    feedback &&
    (feedback.status === "wrong" || feedback.status === "locked")
      ? feedback
      : undefined;
  const keyOnly = !setup.qrPayload && !setup.authenticatorHref;
  const ready =
    code.trim().length > 0 &&
    feedback?.status !== "locked" &&
    feedback?.status !== "verifying";
  const title = t(
    recovery
      ? "web.account.security.setup.recoveryTitle"
      : "web.account.security.setup.title",
  );
  const symbol = setup.qrPayload && (
    <QrCode
      variant="authenticator"
      value={setup.qrPayload}
      aria-label={t("web.account.security.setup.qrLabel")}
    />
  );
  const accept = (
    <Button
      type="submit"
      form={form}
      size="page-action"
      variant="primary"
      loading={busy}
      disabled={(!controls && !ready) || feedback?.status === "locked"}
    >
      {t(
        recovery
          ? "web.account.security.setup.recoverySubmit"
          : "web.account.security.setup.submit",
      )}
    </Button>
  );
  const cancel = (backHref || !controls) && (
    <Button
      size={phone ? "touch" : "page-action"}
      variant={phone && !recovery ? "secondary" : "ghost"}
      render={backHref ? <a href={backHref} /> : undefined}
      onClick={backHref ? undefined : onClose}
    >
      {t(
        recovery
          ? "web.account.security.setup.backToSignIn"
          : "web.account.security.setup.cancel",
      )}
    </Button>
  );
  const body = (
    <AccountForm
      id={form}
      busy={busy}
      errors={controls && feedback?.message}
      focusKey={controls && !busy ? feedback?.status : undefined}
      controls={controls}
      onSubmit={() => {
        if (ready) onVerify(code);
      }}
    >
      <div
        className={styles.form}
        data-recovery={recovery || undefined}
        data-required-marker={!controls || undefined}
      >
        <div ref={early} className={styles.setupGrid}>
          <div className={styles.scan}>
            {phone && !keyOnly && (
              <>
                <p>{t("web.account.security.setup.addApp", { brand })}</p>
                <Button
                  size="page-action"
                  render={
                    setup.authenticatorHref ? (
                      <a href={setup.authenticatorHref} />
                    ) : undefined
                  }
                  onClick={
                    setup.authenticatorHref
                      ? undefined
                      : () => {
                          setShowManual(true);
                        }
                  }
                >
                  {t("web.account.security.setup.openInAuthenticator")}
                </Button>
                {showManual && (
                  <p className={styles.muted} role="status">
                    {t("web.account.security.setup.addManually", { brand })}
                  </p>
                )}
              </>
            )}
            {!phone && symbol && (
              <>
                <p>{t("web.account.security.setup.scanQr")}</p>
                {symbol}
              </>
            )}
            {!phone && setup.authenticatorHref && (
              <div className={styles.appLink}>
                <Link href={setup.authenticatorHref}>
                  {t("web.account.security.setup.openInAuthenticator")}
                </Link>
              </div>
            )}
            <div className={styles.manual} data-alone={keyOnly || undefined}>
              {!phone && !recovery && symbol ? (
                <Disclosure>
                  <DisclosureTrigger
                    variant="inline"
                    className={styles.qrTrigger}
                  >
                    {t("web.account.security.setup.cantScan")}
                  </DisclosureTrigger>
                  <DisclosurePanel>
                    <div className={styles.manualRow}>
                      <code ref={key}>
                        {setup.key.match(/.{1,4}/gu)?.join(" ")}
                      </code>
                      <CopyButton
                        iconOnly
                        label={t("web.account.security.setup.copyKey")}
                        text={setup.key}
                        selectionRef={key}
                      />
                    </div>
                  </DisclosurePanel>
                </Disclosure>
              ) : (
                <>
                  <span>
                    {t(
                      keyOnly
                        ? "web.account.security.setup.enterKey"
                        : "web.account.security.setup.orEnterKey",
                    )}
                  </span>
                  <div className={styles.manualRow}>
                    <code ref={key}>
                      {setup.key.match(/.{1,4}/gu)?.join(" ")}
                    </code>
                    <CopyButton
                      iconOnly
                      label={t("web.account.security.setup.copyKey")}
                      text={setup.key}
                      selectionRef={key}
                    />
                  </div>
                </>
              )}
            </div>
            {phone && symbol && (
              <Disclosure
                open={Boolean(setup.qrOpen)}
                onOpenChange={onQrOpenChange}
              >
                <DisclosureTrigger
                  variant="inline"
                  className={styles.qrTrigger}
                >
                  {t("web.account.security.setup.showQr")}
                </DisclosureTrigger>
                <DisclosurePanel>
                  <div className={styles.qrPreview}>
                    {symbol}
                    <p className={styles.muted}>
                      {t("web.account.security.setup.scanOtherDevice")}
                    </p>
                  </div>
                </DisclosurePanel>
              </Disclosure>
            )}
          </div>
          <AuthenticatorField
            label={t("web.account.security.code.label")}
            codeRule={setup.codeRule}
            codeFormat={setup.codeFormat}
            value={code}
            verification={feedback}
            busy={busy}
            phone={phone}
            pinError={pinError}
            describedBy={pinnedError ? errorId : undefined}
            onEdit={setCode}
          />
        </div>
        <p className={styles.muted}>
          {t(
            recovery
              ? "web.account.security.setup.otherBrowsersRecoveryNote"
              : "web.account.security.setup.otherBrowsersNote",
          )}
        </p>
      </div>
    </AccountForm>
  );
  if (recovery)
    return (
      <AccountFocused
        appearance="outcome"
        title={title}
        titleSize="section"
        primaryAction={accept}
        secondaryAction={cancel}
        actionLayout="stack"
      >
        <p className={styles.recoveryLead}>
          {t("web.account.security.setup.recoveryLead")}
        </p>
        <AccountAlert notice={notice} />
        {body}
      </AccountFocused>
    );
  return (
    <ActionDialog
      className={styles.setupDialog}
      backLabel={t("web.account.security.setup.backLabel")}
      appearance="form"
      scrollFade
      title={title}
      description={t("web.account.security.setup.description")}
      phone={phone}
      onClose={onClose}
      beforeFooter={
        pinnedError && (
          <p
            id={errorId}
            className={styles.pinnedError}
            role="alert"
            data-status={pinnedError.status}
          >
            <Icon
              icon={pinnedError.status === "locked" ? Clock : CircleAlert}
            />
            <span>
              {pinnedError.message ??
                t(
                  pinnedError.status === "locked"
                    ? "web.account.security.code.locked"
                    : "web.account.security.code.wrong",
                )}
            </span>
          </p>
        )
      }
      actions={
        <>
          {cancel}
          {accept}
        </>
      }
    >
      {body}
    </ActionDialog>
  );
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
  const [code, setCode] = useState(dialog.verification?.value ?? "");
  const removing = dialog.kind === "remove";
  const verification =
    dialog.verification?.status === "wrong" &&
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
      blockedLabel={t("web.account.security.code.enter")}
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
  const [code, setCode] = useState(dialog.verification?.value ?? "");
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
    dialog.verification?.status === "wrong" &&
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
  onQrOpenChange,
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
  onQrOpenChange: (open: boolean) => void;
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
          onQrOpenChange={onQrOpenChange}
          onClose={onClose}
          onVerify={(code) => {
            onSubmit({ kind: "setup", code });
          }}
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
