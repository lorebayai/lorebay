"use client";

import { isReleased } from "../../../../capabilities";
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
import {
  AccountPage,
  useAccountDestination,
  type AccountPageProps,
} from "../account-page";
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
  setupStarting?: boolean;
  requiredBy?: string;
  affectedOrganizations?: readonly string[];
  tokenCount: number;
  showSecurityEmails?: boolean;
  dialog?: SecurityDialog;
  feedback?: string;
  section?: "sessions" | "two-step";
  onOpen: (change: SecurityChange) => void;
  onClose: () => void;
  onQrOpenChange: (open: boolean) => void;
  onSubmit: (action: SecuritySubmission) => void;
};

function changesSecondStep(
  kind: SecurityChange["kind"] | SecurityDialog["kind"],
): boolean {
  return kind === "setup" || kind === "remove" || kind === "new";
}

function needsSecondStep(dialog: SecurityDialog): boolean {
  return dialog.kind === "fresh"
    ? dialog.step === "code" || changesSecondStep(dialog.change.kind)
    : changesSecondStep(dialog.kind);
}

function operationKey(dialog: SecurityDialog) {
  const operation = dialog.kind === "fresh" ? dialog.change : dialog;
  const prefix = dialog.kind === "fresh" ? "fresh-" : "";
  if (operation.kind === "password")
    return `${prefix}password-${operation.isNew ? "set" : "change"}`;
  if (operation.kind === "provider")
    return `${prefix}${operation.change}-${operation.provider.id}`;
  if (operation.kind === "sign-out-browser")
    return `${prefix}sign-out-browser-${operation.session.id}`;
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
  const { method, value, set, change, blockedReason } = entry;
  const action = change && (
    <Button
      size={phone ? "touch" : "page-action"}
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
      ) : set ? (
        "Set"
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
      className={styles.methodRow}
      data-phone={phone || undefined}
      data-has-action={change && !blockedReason ? "" : undefined}
      data-has-reason={blockedReason ? "" : undefined}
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
  setupStarting,
  requiredBy,
  affectedOrganizations = [],
  tokenCount,
  showSecurityEmails = true,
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
  const agentsHref = useAccountDestination(
    page.frame,
    "my_agents",
    page.frame.personalLinks.agents,
  );
  const activeDialog =
    dialog && (showSecondStep || !needsSecondStep(dialog)) ? dialog : undefined;
  const orderedBrowsers = [...browsers].sort(
    (a, b) => Number(Boolean(b.current)) - Number(Boolean(a.current)),
  );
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
        const openChange = guardChange((change: SecurityChange) => {
          if (showSecondStep || !changesSecondStep(change.kind)) onOpen(change);
        });
        const required = showSecondStep && !authenticator && requiredBy;
        const otherLiveBrowsers = browsers.filter(
          (browser) => !browser.current && browser.live !== false,
        );
        const scrollBrowsers = phone && browsers.length > 5;
        const ways =
          methods.length > 0 ? (
            <SettingsTray
              heading="Ways to sign in"
              icon={KeyRound}
              trayClassName={phone ? styles.flatTray : undefined}
            >
              <div>
                {methods.map((entry) => (
                  <SignInMethodRow
                    key={entry.key ?? securityMethodKey(entry.method)}
                    entry={entry}
                    phone={phone}
                    onOpen={openChange}
                  />
                ))}
              </div>
            </SettingsTray>
          ) : null;
        const step = showSecondStep && (
          <div
            ref={
              section === "two-step" && !activeDialog ? focusSection : undefined
            }
            tabIndex={-1}
            className={styles.section}
            role="group"
            aria-label="Two-step sign-in"
          >
            <SettingsTray
              heading="Two-step sign-in"
              icon={ShieldCheck}
              trayClassName={phone ? styles.flatTray : undefined}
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
                      loading={setupStarting}
                      variant={
                        authenticator
                          ? "ghost"
                          : activeDialog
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
            ref={
              section === "sessions" && !activeDialog ? focusSection : undefined
            }
            tabIndex={-1}
            className={styles.section}
            role="group"
            aria-label="Where you’re signed in"
          >
            <SettingsTray
              heading="Where you’re signed in"
              icon={Monitor}
              trayClassName={phone ? styles.flatTray : undefined}
            >
              <div
                className={styles.browsers}
                data-phone={phone || undefined}
                data-scroll={scrollBrowsers || undefined}
                tabIndex={scrollBrowsers ? 0 : undefined}
                role={scrollBrowsers ? "region" : undefined}
                aria-label={scrollBrowsers ? "Signed-in browsers" : undefined}
              >
                {orderedBrowsers.map((browser) => (
                  <SettingsRow
                    key={browser.id}
                    className={styles.browserRow}
                    data-has-action={
                      browser.live !== false && !browser.current
                        ? ""
                        : undefined
                    }
                    label={browser.name}
                    leading={
                      <Icon icon={browser.mobile ? Smartphone : Monitor} />
                    }
                    value={
                      browser.live === false ? null : (
                        <span className={styles.browserFacts}>
                          {browser.current && <strong>This browser</strong>}
                          <span>Signed in {browser.lastSignIn}</span>
                        </span>
                      )
                    }
                    action={
                      browser.current ? undefined : browser.live === false ? (
                        <span className={styles.muted}>Signed out</span>
                      ) : (
                        <Button
                          className={phone ? styles.browserSignOut : undefined}
                          size={phone ? "touch" : "page-action"}
                          variant="secondary"
                          aria-label={`Sign out ${browser.name}`}
                          onClick={() => {
                            openChange({
                              kind: "sign-out-browser",
                              session: browser,
                            });
                          }}
                        >
                          Sign out…
                        </Button>
                      )
                    }
                  />
                ))}
              </div>
              {otherLiveBrowsers.length > 0 ? (
                <div
                  className={styles.sessionsFoot}
                  data-phone={phone || undefined}
                >
                  <Button
                    className={phone ? styles.sessionsFootAction : undefined}
                    variant="secondary"
                    size={phone ? "touch" : "page-action"}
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
                      ? ` and ${String(tokenCount)} personal ${tokenCount === 1 ? "token" : "tokens"}`
                      : ""}
                    .
                  </p>
                  <p>
                    Agents stay connected.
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
                              event.altKey
                            )
                              return;
                            event.preventDefault();
                            page.frame.onNavigate(agentsHref);
                          }}
                        >
                          My agents
                        </Link>
                      </>
                    )}
                  </p>
                </div>
              ) : (
                <p className={styles.onlyBrowser}>
                  This is the only browser signed in.
                </p>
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
            {showSecurityEmails && (
              <p className={styles.securityEmails}>
                Security emails are always sent.
              </p>
            )}
            <ConfirmDialogPresence
              selection={activeDialog}
              waitForExitOnReplacement={(current, next) =>
                showSecondStep &&
                current.kind === "new" &&
                next.kind === "backup"
              }
              presentation={(dialog) =>
                phone &&
                (dialog.kind === "remove" ||
                  dialog.kind === "new" ||
                  dialog.kind === "sign-out" ||
                  dialog.kind === "sign-out-browser" ||
                  (dialog.kind === "provider" && dialog.change === "unlink"))
                  ? "sheet"
                  : "dialog"
              }
            >
              {(dialog, presence) => {
                const allowed = showSecondStep || !needsSecondStep(dialog);
                return (
                  <Activity
                    mode={
                      offline &&
                      activeDialog === dialog &&
                      dialog.kind !== "backup"
                        ? "hidden"
                        : "visible"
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
                      onQrOpenChange={(open) => {
                        if (allowed) onQrOpenChange(open);
                      }}
                      onSubmit={
                        dialog.kind === "backup"
                          ? onSubmit
                          : guardChange((action) => {
                              if (allowed) onSubmit(action);
                            })
                      }
                    />
                  </Activity>
                );
              }}
            </ConfirmDialogPresence>
          </div>
        );
      }}
    </AccountPage>
  );
}
