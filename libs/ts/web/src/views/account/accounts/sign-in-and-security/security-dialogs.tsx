"use client";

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
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { ProviderMark } from "@lorebay/ui/provider-mark";
import { QrCode } from "@lorebay/ui/qr-code";
import { SecretOnceField } from "@lorebay/ui/secret-once-field";
import { useId, useRef, useState, type ReactNode } from "react";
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

function AuthenticatorField({
  label,
  value,
  verification,
  codeRule,
  busy,
  phone,
  onEdit,
}: {
  label: string;
  value: string;
  verification?: CodeFeedback;
  codeRule?: string;
  busy?: boolean;
  phone: boolean;
  onEdit: (next: string) => void;
}) {
  const status = verification?.status;
  return (
    <div className={styles.codeField} data-phone={phone || undefined}>
      <AccountTextField
        name="code"
        label={label}
        value={value}
        hint={codeRule}
        error={
          status === "wrong"
            ? (verification?.message ??
              "That code didn't work. Check your app and try again.")
            : undefined
        }
        autoComplete="one-time-code"
        readOnly={busy || status === "verifying" || status === "locked"}
        onChange={onEdit}
      />
      {(status === "verifying" || status === "locked") && (
        <p role="status">
          {verification?.message ??
            (status === "verifying"
              ? "Checking…"
              : "Too many tries. Try again later.")}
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
  const form = useId();
  const key = useRef<HTMLElement>(null);
  const [code, setCode] = useState(setup.verification?.value ?? "");
  const early = useEarlyCode(setCode);
  const [showManual, setShowManual] = useState(false);
  const feedback =
    setup.verification?.status === "wrong" &&
    setup.verification.value?.trim() !== code.trim()
      ? undefined
      : setup.verification;
  const keyOnly = !setup.qrPayload && !setup.authenticatorHref;
  const ready =
    code.trim().length > 0 &&
    feedback?.status !== "locked" &&
    feedback?.status !== "verifying";
  const title = recovery
    ? "Set up a new authenticator"
    : "Set up two-step sign-in";
  const symbol = setup.qrPayload && (
    <QrCode
      variant="authenticator"
      value={setup.qrPayload}
      aria-label="Authenticator setup QR code"
    />
  );
  const accept = (
    <Button
      type="submit"
      form={form}
      size="page-action"
      variant="primary"
      loading={busy}
      disabled={!controls && !ready}
    >
      {recovery ? "Set up authenticator" : "Turn on and view codes"}
    </Button>
  );
  const cancel = (backHref || !controls) && (
    <Button
      size={phone ? "touch" : "page-action"}
      variant={phone && !recovery ? "secondary" : "ghost"}
      render={backHref ? <a href={backHref} /> : undefined}
      onClick={backHref ? undefined : onClose}
    >
      {recovery ? "Back to sign in" : "Cancel"}
    </Button>
  );
  const body = (
    <AccountForm
      id={form}
      busy={busy}
      errors={controls && feedback?.message}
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
                <p>Add Lorebay to your authenticator app</p>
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
                  Open in your authenticator
                </Button>
                {showManual && (
                  <p className={styles.muted} role="status">
                    Add Lorebay manually using the key below.
                  </p>
                )}
              </>
            )}
            {!phone && symbol && (
              <>
                <p>Scan with your authenticator app</p>
                {symbol}
              </>
            )}
            {!phone && setup.authenticatorHref && (
              <div className={styles.appLink}>
                <Link href={setup.authenticatorHref}>
                  Open in your authenticator
                </Link>
              </div>
            )}
            <div className={styles.manual} data-alone={keyOnly || undefined}>
              <span>{keyOnly ? "Enter this key" : "Or enter this key"}</span>
              <div className={styles.manualRow}>
                <code ref={key}>{setup.key.match(/.{1,4}/gu)?.join(" ")}</code>
                <CopyButton
                  iconOnly
                  label="Copy setup key"
                  text={setup.key}
                  selectionRef={key}
                />
              </div>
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
                  Show the QR code
                </DisclosureTrigger>
                <DisclosurePanel>
                  <div className={styles.qrPreview}>
                    {symbol}
                    <p className={styles.muted}>Scan it from another device.</p>
                  </div>
                </DisclosurePanel>
              </Disclosure>
            )}
          </div>
          <AuthenticatorField
            label="Code from your authenticator app"
            codeRule={setup.codeRule}
            value={code}
            verification={feedback}
            busy={busy}
            phone={phone}
            onEdit={setCode}
          />
        </div>
        <p className={styles.muted}>
          Every other browser signed in to your account is signed out.
          {!recovery && " Next, save 10 backup codes."}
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
          You signed in with a backup code. Set up your authenticator app again
          to continue.
        </p>
        <AccountAlert notice={notice} />
        {body}
      </AccountFocused>
    );
  return (
    <ActionDialog
      backLabel="Back to Sign-in & security"
      appearance="form"
      title={title}
      description="Step 1 of 2 · Connect your authenticator"
      phone={phone}
      onClose={onClose}
      actions={<Actions phone={phone} accept={accept} cancel={cancel} />}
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
      title={removing ? "Remove two-step sign-in?" : "Make new backup codes?"}
      description={
        removing
          ? "When you sign in, you’ll no longer enter a code from your authenticator app."
          : "Your unused backup codes will stop working. You’ll see the 10 new codes once."
      }
      consequences={
        removing &&
        organizations.length > 0 && (
          <ConsequenceList
            variant="counts"
            summary="You’ll lose access to these organizations, and your personal tokens there will be held until you set up two-step sign-in again."
            items={organizations.map((org) => ({ id: org, content: org }))}
          />
        )
      }
      variant="required-reason"
      reason={
        <AuthenticatorField
          label="Code from your authenticator app"
          value={code}
          verification={verification}
          codeRule={dialog.codeRule}
          phone={phone}
          onEdit={setCode}
        />
      }
      reasonFilled={code.trim().length > 0 && verification?.status !== "locked"}
      confirmDisabled={verification?.status === "verifying"}
      blockedLabel="Enter your code"
      tone="danger"
      cancelLabel={
        dialog.unconfirmed
          ? "Close"
          : removing
            ? "Keep two-step sign-in"
            : "Keep existing codes"
      }
      confirmLabel={
        removing ? "Remove two-step sign-in" : "Make new backup codes"
      }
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
  const form = useId();
  const [password, setPassword] = useState(dialog.initialPassword ?? "");
  const [edited, setEdited] = useState(false);
  return (
    <ActionDialog
      backLabel="Back to Sign-in & security"
      appearance="form"
      phone={phone}
      title={dialog.isNew ? "Set a password" : "Change password"}
      description="Every other browser signed in to your account is signed out. Your tokens, CLI sign-ins and agents stay connected."
      onClose={onClose}
      actions={
        <Actions
          phone={phone}
          accept={
            <Button
              type="submit"
              form={form}
              variant="primary"
              size="page-action"
              loading={dialog.busy}
            >
              {dialog.isNew ? "Set password" : "Change password"}
            </Button>
          }
          cancel={
            <Button size="page-action" variant="ghost" onClick={onClose}>
              Keep current sign-in
            </Button>
          }
        />
      }
    >
      <form
        id={form}
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          if (!dialog.busy) {
            setEdited(false);
            onSubmit({ kind: "password", password });
          }
        }}
      >
        <AccountPasswordField
          label="New password"
          required
          autoComplete="new-password"
          value={password}
          hint={dialog.passwordRule}
          error={edited ? undefined : dialog.error}
          onChange={(next) => {
            setPassword(next);
            setEdited(true);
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
      ? "Your session ended. Sign in to continue to two-step setup."
      : `Your session ended. Sign in to continue: ${dialog.summary}.`
    : "Sign in again to continue with this change.";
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
      backLabel="Back to Sign-in & security"
      appearance="form"
      title={second ? "Enter your sign-in code" : "Sign in again"}
      description={description}
      phone={phone}
      onClose={onClose}
      actions={
        <Actions
          phone={phone}
          accept={
            <Button
              type="submit"
              form={form}
              variant="primary"
              size="page-action"
              disabled={blocked}
            >
              {!second && method && method.kind !== "password"
                ? `Continue with ${securityMethodLabel(method)}`
                : "Continue"}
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
        id={form}
        className={styles.form}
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
          rows={[{ id: "change", label: "Change", content: dialog.summary }]}
        />
        {!second && dialog.methods.length > 1 && (
          <fieldset className={styles.methods} data-phone={phone || undefined}>
            <legend>Way to sign in</legend>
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
                  {securityMethodLabel(choice)}
                </span>
              </Button>
            ))}
          </fieldset>
        )}
        {second ? (
          <AuthenticatorField
            label="Code from your authenticator app"
            value={code}
            verification={feedback}
            codeRule={dialog.codeRule}
            phone={phone}
            onEdit={setCode}
          />
        ) : choice?.method.kind === "password" ? (
          <AccountPasswordField
            label="Password"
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
                Continue as <EmailAddress address={choice.address} />.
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
  onClose,
  onQrOpenChange,
  onSubmit,
}: {
  presence: ConfirmationPresence;
  dialog: SecurityDialog;
  phone: boolean;
  tokenCount: number;
  organizations: readonly string[];
  onClose: () => void;
  onQrOpenChange: (open: boolean) => void;
  onSubmit: (action: SecuritySubmission) => void;
}) {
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
          title="Sign out everywhere else?"
          description="Every other browser signed in to your account is signed out."
          consequences={
            <>
              <ConsequenceList
                rows={[
                  {
                    id: "current",
                    label: "This browser",
                    content: "Stays signed in",
                  },
                  {
                    id: "cli",
                    label: "CLI sign-ins",
                    content: "End on every device",
                  },
                  ...(tokenCount
                    ? [
                        {
                          id: "tokens",
                          label: "Personal tokens",
                          content: `All ${String(tokenCount)} end`,
                        },
                      ]
                    : []),
                  { id: "agents", label: "Agents", content: "Stay connected" },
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
          confirmLoadingLabel="Signing out…"
          cancelLabel="Keep other browsers signed in"
          confirmLabel="Sign out everywhere else"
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
          title={`Sign out ${dialog.session.name}?`}
          description="That browser will need to sign in again."
          consequences={
            <>
              <ConsequenceList
                className={styles.signOutConsequences}
                rows={[
                  {
                    id: "current",
                    label: "This browser",
                    content: "Stays signed in",
                  },
                  {
                    id: "other",
                    label: "Other browsers & CLI",
                    content: "Stay signed in",
                  },
                  { id: "agents", label: "Agents", content: "Stay connected" },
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
          confirmLoadingLabel="Signing out…"
          cancelLabel="Keep signed in"
          confirmLabel="Sign out browser"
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
            title={`Unlink ${name}?`}
            description={
              <>
                You’ll lose the ability to sign in with {name}
                {dialog.address && (
                  <>
                    {" "}
                    as{" "}
                    <bdi className={styles.unlinkAddress}>{dialog.address}</bdi>
                  </>
                )}
                . Browsers that signed in through {name} will be signed out.
              </>
            }
            cancelLabel={`Keep ${name} linked`}
            confirmLabel={`Unlink ${name}`}
            onConfirm={submit}
          />
        );
      return (
        <ActionDialog
          backLabel="Back to Sign-in & security"
          appearance="form"
          phone={phone}
          onClose={onClose}
          title={`Link ${name}`}
          description={`Continue with ${name} to add it as a way to sign in to Lorebay.`}
          actions={
            <Actions
              phone={phone}
              accept={
                <Button size="page-action" variant="primary" onClick={submit}>
                  {dialog.refused
                    ? `Try again with ${name}`
                    : `Continue with ${name}`}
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
          {dialog.refused && (
            <Notice tone="danger" role="alert">
              That {name} account can&apos;t be linked. Try another one.
            </Notice>
          )}
        </ActionDialog>
      );
    }
  }
}
