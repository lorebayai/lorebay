"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { isReleased } from "../../../../capabilities";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";

import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { ProviderMark } from "@lorebay/ui/provider-mark";
import { SettingsRow, SettingsRows } from "@lorebay/ui/settings-row";
import { SettingsTray } from "@lorebay/ui/tray";
import { Monitor, Smartphone } from "lucide-react";
import { Activity, useCallback, useEffect, useRef, useState } from "react";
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

const isolate = (value: string) => `\u2068${value}\u2069`;

function SignInMethodRow({
  entry,
  phone,
  onOpen,
}: {
  entry: SecurityMethod;
  phone: boolean;
  onOpen: (change: SecurityChange) => void;
}) {
  const t = useTranslations();
  const { method, value, set, change, blockedReason } = entry;
  const label = securityMethodLabel(method, t);
  const triggerChange = () => {
    if (method.kind === "password")
      onOpen({ kind: "password", isNew: change === "set" });
    else if (change === "link" || change === "unlink")
      onOpen({ kind: "provider", provider: method.provider, change });
  };
  const actionLabel =
    method.kind === "password"
      ? change === "set"
        ? t("web.account.security.actions.setPassword")
        : t("web.account.security.actions.changePassword")
      : t(
          change === "link"
            ? "web.account.security.actions.linkLabel"
            : "web.account.security.actions.unlinkLabel",
          { name: isolate(label) },
        );
  const action = !phone && change && (
    <Button
      size="page-action"
      variant="ghost"
      aria-label={actionLabel}
      onClick={triggerChange}
    >
      {change === "set"
        ? t("web.account.security.actions.setPasswordMore")
        : change === "change"
          ? t("web.account.security.actions.changePasswordMore")
          : change === "link"
            ? t("web.account.security.actions.linkMore")
            : t("web.account.security.actions.unlinkMore")}
    </Button>
  );
  const reading =
    method.kind === "password" ? (
      value ? (
        t("web.account.security.methodStatus.changed", { date: value })
      ) : set ? (
        t("web.account.security.methodStatus.set")
      ) : (
        t("web.account.security.methodStatus.notSet")
      )
    ) : value ? (
      <EmailAddress address={value} />
    ) : (
      t("web.account.security.methodStatus.notLinked")
    );
  return (
    <SettingsRow
      className={styles.methodRow}
      data-phone={phone || undefined}
      data-has-reason={blockedReason ? "" : undefined}
      label={label}
      leading={<ProviderMark method={method} decorative />}
      value={reading}
      variant="sign-in"
      stackValue={phone}
      onActivate={phone && change && !blockedReason ? triggerChange : undefined}
      activateLabel={
        phone && change && !blockedReason ? actionLabel : undefined
      }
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
  const t = useTranslations();
  const format = useFormats();
  const showSecondStep =
    supportsSecondStep && isReleased("second_step", page.frame.released);
  const agentsHref = useAccountDestination(
    page.frame,
    "my_agents",
    page.frame.personalLinks.agents,
  );
  const activeDialog =
    dialog && (showSecondStep || !needsSecondStep(dialog)) ? dialog : undefined;
  const liveBrowsers = browsers.filter((browser) => browser.live !== false);
  const orderedBrowsers = [...liveBrowsers].sort(
    (a, b) => Number(Boolean(b.current)) - Number(Boolean(a.current)),
  );
  const [currentExpanded, setCurrentExpanded] = useState(false);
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
        const otherLiveBrowsers = liveBrowsers.filter(
          (browser) => !browser.current,
        );
        const scrollBrowsers = phone && liveBrowsers.length > 5;
        const methodRows = methods.length > 0 && (
          <section
            className={styles.group}
            aria-label={t("web.account.security.waysToSignIn")}
          >
            <SettingsRows>
              {methods.map((entry) => (
                <SignInMethodRow
                  key={entry.key ?? securityMethodKey(entry.method)}
                  entry={entry}
                  phone={phone}
                  onOpen={openChange}
                />
              ))}
            </SettingsRows>
          </section>
        );
        const twoStepRows = showSecondStep && (
          <div
            ref={
              section === "two-step" && !activeDialog ? focusSection : undefined
            }
            tabIndex={-1}
            className={styles.section}
            role="group"
            aria-label={t("web.account.security.twoStep.heading")}
          >
            {required && (
              <p className={styles.requiredNote}>
                {t("web.account.security.twoStep.requiredBy", {
                  org: isolate(required),
                })}
              </p>
            )}
            <SettingsRows>
              <SettingsRow
                variant="sign-in"
                label={t("web.account.security.twoStep.authenticatorApp")}
                value={
                  authenticator ? (
                    <span className={styles.onState}>
                      <span className={styles.onDot} aria-hidden="true" />
                      <span>
                        {t("web.account.security.twoStep.onSince", {
                          date: authenticator.since,
                        })}
                      </span>
                    </span>
                  ) : (
                    t("web.account.security.twoStep.off")
                  )
                }
                onActivate={
                  phone
                    ? () => {
                        openChange({
                          kind: authenticator ? "remove" : "setup",
                        });
                      }
                    : undefined
                }
                action={
                  phone ? undefined : (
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
                      {authenticator
                        ? t("web.account.security.twoStep.removeMore")
                        : t("web.account.security.twoStep.setUpMore")}
                    </Button>
                  )
                }
              />
              {authenticator && (
                <SettingsRow
                  variant="sign-in"
                  label={t("web.account.security.twoStep.backupCodes")}
                  value={t("web.account.security.twoStep.backupCodesLeft", {
                    count: authenticator.backupCodesLeft,
                    total: format.number(10),
                  })}
                  onActivate={
                    phone
                      ? () => {
                          openChange({ kind: "new" });
                        }
                      : undefined
                  }
                  action={
                    phone ? undefined : (
                      <Button
                        size="page-action"
                        variant="ghost"
                        onClick={() => {
                          openChange({ kind: "new" });
                        }}
                      >
                        {t("web.account.security.twoStep.newCodesMore")}
                      </Button>
                    )
                  }
                />
              )}
            </SettingsRows>
          </div>
        );
        const ways =
          methodRows || twoStepRows ? (
            <SettingsTray>
              {required ? (
                <>
                  {twoStepRows}
                  {methodRows}
                </>
              ) : (
                <>
                  {methodRows}
                  {twoStepRows}
                </>
              )}
            </SettingsTray>
          ) : null;
        const where = (
          <div
            ref={
              section === "sessions" && !activeDialog ? focusSection : undefined
            }
            tabIndex={-1}
            className={styles.section}
            role="group"
            aria-label={t("web.account.security.sessions.heading")}
          >
            <SettingsTray heading={t("web.account.security.sessions.heading")}>
              <SettingsRows
                className={styles.browsers}
                data-phone={phone || undefined}
                data-scroll={scrollBrowsers || undefined}
                tabIndex={scrollBrowsers ? 0 : undefined}
                role={scrollBrowsers ? "region" : undefined}
                aria-label={
                  scrollBrowsers
                    ? t("web.account.security.sessions.browsersLabel")
                    : undefined
                }
              >
                {orderedBrowsers.map((browser) => {
                  const shortDate = browser.lastSignInShort;
                  const hasShort =
                    shortDate !== undefined && shortDate !== browser.lastSignIn;
                  const phoneCurrent = phone && Boolean(browser.current);
                  const rowActivates = phone && !offline && !browser.current;
                  const showDetails =
                    hasShort && !rowActivates && !phoneCurrent;
                  return (
                    <SettingsRow
                      key={browser.id}
                      label={browser.name}
                      leading={
                        <Icon icon={browser.mobile ? Smartphone : Monitor} />
                      }
                      value={
                        <span className={styles.browserFacts}>
                          {browser.current ? (
                            <strong>
                              {t("web.account.security.sessions.thisBrowser")}
                            </strong>
                          ) : null}
                          {!phoneCurrent && (
                            <span>
                              {t("web.account.security.sessions.signedInAt", {
                                date: hasShort ? shortDate : browser.lastSignIn,
                              })}
                            </span>
                          )}
                          {phoneCurrent && currentExpanded && (
                            <span className={styles.sessionExactTime}>
                              {t("web.account.security.sessions.signedInAt", {
                                date: browser.lastSignIn,
                              })}
                            </span>
                          )}
                          {showDetails && (
                            <Disclosure>
                              <DisclosureTrigger
                                variant="inline"
                                className={styles.sessionDetailsTrigger}
                              >
                                {t("web.account.security.sessions.showDetails")}
                              </DisclosureTrigger>
                              <DisclosurePanel>
                                <span className={styles.sessionExactTime}>
                                  {t(
                                    "web.account.security.sessions.signedInAt",
                                    { date: browser.lastSignIn },
                                  )}
                                </span>
                              </DisclosurePanel>
                            </Disclosure>
                          )}
                        </span>
                      }
                      onActivate={
                        phoneCurrent
                          ? () => {
                              setCurrentExpanded((open) => !open);
                            }
                          : rowActivates
                            ? () => {
                                openChange({
                                  kind: "sign-out-browser",
                                  session: browser,
                                });
                              }
                            : undefined
                      }
                      activateLabel={
                        phoneCurrent
                          ? undefined
                          : rowActivates
                            ? t(
                                "web.account.security.sessions.signOutBrowserLabel",
                                { name: isolate(browser.name) },
                              )
                            : undefined
                      }
                      action={
                        phone || browser.current ? undefined : (
                          <Button
                            size="page-action"
                            variant="ghost"
                            aria-label={t(
                              "web.account.security.sessions.signOutBrowserLabel",
                              { name: isolate(browser.name) },
                            )}
                            onClick={() => {
                              openChange({
                                kind: "sign-out-browser",
                                session: browser,
                              });
                            }}
                          >
                            {t("web.account.security.sessions.signOutMore")}
                          </Button>
                        )
                      }
                    />
                  );
                })}
              </SettingsRows>
              {otherLiveBrowsers.length > 0 && (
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
                    {t("web.account.security.sessions.signOutEverywhereMore")}
                  </Button>
                  <p>
                    {t("web.account.security.sessions.everyOtherBrowser", {
                      count: tokenCount,
                    })}
                  </p>
                  <p>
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
                              event.altKey
                            )
                              return;
                            event.preventDefault();
                            page.frame.onNavigate(agentsHref);
                          }}
                        >
                          {t("web.account.security.sessions.myAgents")}
                        </Link>
                      </>
                    )}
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
                {ways}
                {where}
              </>
            ) : phone ? (
              <>
                {where}
                {ways}
              </>
            ) : (
              <>
                {ways}
                {where}
              </>
            )}
            {showSecurityEmails && (
              <p className={styles.securityEmails}>
                {t("web.account.security.securityEmails")}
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
