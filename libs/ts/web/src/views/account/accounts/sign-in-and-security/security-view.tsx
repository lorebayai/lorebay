"use client";

import { isReleased } from "../../../../release";
import { routePath } from "../../../../routes";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";

import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { ProviderMark } from "@lorebay/ui/provider-mark";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { SettingsTray } from "@lorebay/ui/tray";
import { KeyRound, Monitor, ShieldCheck, Smartphone } from "lucide-react";
import { Activity, useCallback, useEffect, useRef } from "react";
import { EmailAddress } from "../../../../shell/dialog-parts";
import { AccountPage, type AccountPageProps } from "../account-page";
import { SecurityOverlay } from "./security-dialogs";
import {
  securityMethodKey,
  securityMethodLabel,
  type BrowserSession,
  type SecurityChange,
  type SecurityDialog,
  type SecurityMethod,
  type SecuritySubmission,
} from "./security-model";
import styles from "./security-view.module.css";

type Authenticator = {
  since: string;
  backupCodesLeft: number;
};

export type SecurityViewProps = AccountPageProps & {
  methods: readonly SecurityMethod[];
  browsers: readonly BrowserSession[];
  supportsSecondStep: boolean;
  authenticator?: Authenticator;
  requiredBy?: string;
  affectedOrganizations?: readonly string[];
  tokenCount: number;
  dialog?: SecurityDialog;
  feedback?: string;
  section?: "sessions" | "two-step";
  onOpen: (change: SecurityChange) => void;
  onClose: () => void;
  onQrOpenChange: (open: boolean) => void;
  onSubmit: (action: SecuritySubmission) => void;
};

function operationKey(dialog: SecurityDialog) {
  const operation = dialog.kind === "fresh" ? dialog.change : dialog;
  const prefix = dialog.kind === "fresh" ? "fresh-" : "";
  if (operation.kind === "password")
    return `${prefix}password-${operation.isNew ? "set" : "change"}`;
  if (operation.kind === "provider")
    return `${prefix}${operation.change}-${operation.provider.id}`;
  return `${prefix}${operation.kind}`;
}

function SignInMethodRow({
  entry,
  phone,
  onOpen,
}: {
  entry: SecurityMethod;
  phone: boolean;
  onOpen: (change: SecurityChange) => void;
}) {
  const { method, value, change, blockedReason } = entry;
  const action = change && (
    <Button
      size="page-action"
      variant="ghost"
      aria-label={
        method.kind === "password"
          ? change === "set"
            ? "Set a password"
            : "Change password"
          : `${change === "link" ? "Link" : "Unlink"} ${securityMethodLabel(method)}`
      }
      onClick={() => {
        if (method.kind === "password")
          onOpen({ kind: "password", isNew: change === "set" });
        else if (change === "link" || change === "unlink")
          onOpen({ kind: "provider", provider: method.provider, change });
      }}
    >
      {change === "set"
        ? "Set a password…"
        : change === "change"
          ? "Change password…"
          : change === "link"
            ? "Link…"
            : "Unlink…"}
    </Button>
  );
  const reading =
    method.kind === "password" ? (
      value ? (
        `Changed ${value}`
      ) : (
        "Not set"
      )
    ) : value ? (
      <EmailAddress address={value} />
    ) : (
      "Not linked"
    );
  return (
    <SettingsRow
      label={securityMethodLabel(method)}
      leading={<ProviderMark method={method} decorative />}
      value={reading}
      variant="sign-in"
      stackValue={phone}
      {...(blockedReason ? { reason: blockedReason } : { action })}
    />
  );
}

export function SecurityView({
  methods,
  browsers,
  supportsSecondStep,
  authenticator,
  requiredBy,
  affectedOrganizations = [],
  tokenCount,
  dialog,
  feedback,
  section,
  onOpen,
  onClose,
  onQrOpenChange,
  onSubmit,
  ...page
}: SecurityViewProps) {
  const showSecondStep =
    supportsSecondStep && isReleased("second_step", page.frame.released);
  const agentsHref = page.frame.personalLinks.agents ?? routePath("my_agents");
  const status = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (feedback) status.current?.focus({ preventScroll: true });
  }, [feedback]);
  const focusSection = useCallback((node: HTMLDivElement | null) => {
    node?.focus();
  }, []);

  return (
    <AccountPage {...page} screen="sign-in-and-security">
      {(phone, offline, guardChange) => {
        const openChange = guardChange(onOpen);
        const required = showSecondStep && !authenticator && requiredBy;
        const scrollBrowsers = phone && browsers.length > 5;
        const ways = (
          <SettingsTray heading="Ways to sign in" icon={KeyRound}>
            <div>
              {methods.map((entry) => (
                <SignInMethodRow
                  key={securityMethodKey(entry.method)}
                  entry={entry}
                  phone={phone}
                  onOpen={openChange}
                />
              ))}
            </div>
          </SettingsTray>
        );
        const step = showSecondStep && (
          <div
            ref={section === "two-step" && !dialog ? focusSection : undefined}
            tabIndex={-1}
            className={styles.section}
            role="group"
            aria-label="Two-step sign-in"
          >
            <SettingsTray
              heading="Two-step sign-in"
              icon={ShieldCheck}
              description={
                required
                  ? `${requiredBy} requires two-step sign-in.`
                  : undefined
              }
            >
              <div>
                <SettingsRow
                  variant="sign-in"
                  label="Authenticator app"
                  value={
                    authenticator ? `On since ${authenticator.since}` : "Off"
                  }
                  action={
                    <Button
                      size="page-action"
                      variant={
                        authenticator
                          ? "ghost"
                          : dialog
                            ? "secondary"
                            : "primary"
                      }
                      onClick={() => {
                        openChange({
                          kind: authenticator ? "remove" : "setup",
                        });
                      }}
                    >
                      {authenticator ? "Remove…" : "Set up…"}
                    </Button>
                  }
                />
                {authenticator && (
                  <SettingsRow
                    variant="sign-in"
                    label="Backup codes"
                    value={`${String(authenticator.backupCodesLeft)} of 10 left`}
                    action={
                      <Button
                        size="page-action"
                        variant="ghost"
                        onClick={() => {
                          openChange({ kind: "new" });
                        }}
                      >
                        New codes…
                      </Button>
                    }
                  />
                )}
              </div>
            </SettingsTray>
          </div>
        );
        const where = (
          <div
            ref={section === "sessions" && !dialog ? focusSection : undefined}
            tabIndex={-1}
            className={styles.section}
            role="group"
            aria-label="Where you’re signed in"
          >
            <SettingsTray heading="Where you’re signed in" icon={Monitor}>
              <div
                className={styles.browsers}
                data-scroll={scrollBrowsers || undefined}
                tabIndex={scrollBrowsers ? 0 : undefined}
                role={scrollBrowsers ? "region" : undefined}
                aria-label={scrollBrowsers ? "Signed-in browsers" : undefined}
              >
                {browsers.map((browser) => (
                  <SettingsRow
                    key={browser.id}
                    label={browser.name}
                    leading={
                      <Icon icon={browser.mobile ? Smartphone : Monitor} />
                    }
                    value={
                      <span className={styles.browserFacts}>
                        {browser.current && <strong>This browser</strong>}
                        <span>Signed in {browser.lastSignIn}</span>
                      </span>
                    }
                  />
                ))}
              </div>
              {browsers.some((browser) => !browser.current) && (
                <div
                  className={styles.sessionsFoot}
                  data-phone={phone || undefined}
                >
                  <Button
                    variant="ghost"
                    size="page-action"
                    onClick={() => {
                      openChange({ kind: "sign-out" });
                    }}
                  >
                    Sign out everywhere else…
                  </Button>
                  <p>
                    Every other browser signed in to your account is signed out.
                    Ends your CLI sign-ins
                    {tokenCount
                      ? ` and ${String(tokenCount)} personal tokens`
                      : ""}
                    .
                  </p>
                  <p>
                    Agents stay connected.{" "}
                    <Link
                      href={agentsHref}
                      onClick={(event) => {
                        if (
                          event.metaKey ||
                          event.ctrlKey ||
                          event.shiftKey ||
                          event.altKey
                        )
                          return;
                        event.preventDefault();
                        page.frame.onNavigate(agentsHref);
                      }}
                    >
                      My agents
                    </Link>
                  </p>
                </div>
              )}
            </SettingsTray>
          </div>
        );
        return (
          <div className={styles.page}>
            {feedback && (
              <p
                className={styles.feedback}
                role="status"
                tabIndex={-1}
                ref={status}
              >
                {feedback}
              </p>
            )}
            {required ? (
              <>
                {step}
                {ways}
                {where}
              </>
            ) : phone ? (
              <>
                {where}
                {ways}
                {step}
              </>
            ) : (
              <>
                {ways}
                {step}
                {where}
              </>
            )}
            <p className={styles.securityEmails}>
              Security emails are always sent.
            </p>
            <ConfirmDialogPresence
              selection={dialog ?? undefined}
              waitForExitOnReplacement={(current, next) =>
                current.kind === "new" && next.kind === "backup"
              }
              presentation={(dialog) =>
                phone &&
                (dialog.kind === "remove" ||
                  dialog.kind === "new" ||
                  dialog.kind === "sign-out" ||
                  (dialog.kind === "provider" && dialog.change === "unlink"))
                  ? "sheet"
                  : "dialog"
              }
            >
              {(dialog, presence) => (
                <Activity
                  mode={
                    offline && dialog.kind !== "backup" ? "hidden" : "visible"
                  }
                >
                  <SecurityOverlay
                    presence={presence}
                    key={operationKey(dialog)}
                    dialog={dialog}
                    phone={phone}
                    tokenCount={tokenCount}
                    organizations={affectedOrganizations}
                    onClose={onClose}
                    onQrOpenChange={onQrOpenChange}
                    onSubmit={
                      dialog.kind === "backup"
                        ? onSubmit
                        : guardChange(onSubmit)
                    }
                  />
                </Activity>
              )}
            </ConfirmDialogPresence>
          </div>
        );
      }}
    </AccountPage>
  );
}
