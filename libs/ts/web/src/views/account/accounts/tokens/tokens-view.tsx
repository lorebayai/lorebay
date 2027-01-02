"use client";

import { useTranslations } from "#translator";
import { AccessRecordRow } from "@lorebay/ui/access-record-row";
import { Button } from "@lorebay/ui/button";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import {
  SecretOnceField,
  type SecretOnceDismissal,
} from "@lorebay/ui/secret-once-field";
import { SettingsTray } from "@lorebay/ui/tray";
import type { Translate } from "@lorebay/ui/messages";
import { MoreHorizontal } from "lucide-react";
import { Activity, useRef, useState, type RefObject } from "react";
import { PageListState } from "../../../../shell/state-view";
import {
  AccountPage,
  useAccountDestination,
  type AccountPageProps,
} from "../account-page";
import {
  TokenDetailDialog,
  TokenForm,
  TokenProofDialog,
  TokenReferenceBody,
} from "./token-dialogs";
import {
  isEndedTokenState,
  isExpiringSoon,
  tokenReach,
  type TokenDialog,
  type TokenDraft,
  type TokenNamespace,
  type TokenProofOptions,
  type TokenRecord,
  type TokenState,
} from "./token-model";
import styles from "./tokens-view.module.css";

export type TokensViewProps = AccountPageProps & {
  tokens: readonly Extract<TokenRecord, { kind: "token" }>[];
  terminals: readonly Extract<TokenRecord, { kind: "terminal" }>[];
  namespaces: readonly TokenNamespace[];
  dialog?: TokenDialog;
  proof?: TokenProofOptions;
  feedback?: string;
  reference: { actorExample: string };
  hideHeaderAction?: boolean;
  returnFocusRef?: RefObject<HTMLElement | null>;
  onOpenCreate: () => void;
  onOpenDetail: (id: string) => void;
  onOpenEnd: (id: string, kind: TokenRecord["kind"]) => void;
  onClose: () => void;
  onBackToForm: (draft: TokenDraft) => void;
  onSubmit: (draft: TokenDraft) => void;
  onVerifyPassword: (draft: TokenDraft, password: string) => void;
  onEnd: (id: string, kind: TokenRecord["kind"]) => void;
  onDismissSecret: (id: string, result: SecretOnceDismissal) => void;
};

function tokenStateLabel(t: Translate, state: TokenState): string {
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

function tokenStatus(
  t: Translate,
  item: Extract<TokenRecord, { kind: "token" }>,
): { label: string; tone: "neutral" | "risk" | "info" } {
  if (item.state === "active") {
    if (isExpiringSoon(item.daysLeft, item.state)) {
      const days = Math.max(0, item.daysLeft);
      return {
        label:
          days === 0
            ? t("web.account.tokens.endsToday")
            : t("web.account.tokens.endsInDays", { count: days }),
        tone: "risk",
      };
    }
    return {
      label: t("web.account.tokens.endsDate", { date: item.expiresLabel }),
      tone: "neutral",
    };
  }
  if (item.state === "waiting") {
    return { label: tokenStateLabel(t, item.state), tone: "info" };
  }
  if (item.state === "held") {
    return { label: tokenStateLabel(t, item.state), tone: "risk" };
  }
  return { label: tokenStateLabel(t, item.state), tone: "neutral" };
}

export function TokensView({
  compact,
  guardChange,
  frame,
  state,
  onRetry,
  onBack,
  ...props
}: TokensViewProps) {
  return (
    <AccountPage
      compact={compact}
      guardChange={guardChange}
      frame={frame}
      state={state}
      onRetry={onRetry}
      onBack={onBack}
      screen="tokens"
    >
      {(compact, offline, guardChange) => (
        <TokensBody
          compact={compact}
          frame={frame}
          {...props}
          offline={offline}
          onOpenCreate={guardChange(props.onOpenCreate)}
          onOpenEnd={guardChange(props.onOpenEnd)}
          onSubmit={guardChange(props.onSubmit)}
          onVerifyPassword={guardChange(props.onVerifyPassword)}
          onEnd={guardChange(props.onEnd)}
        />
      )}
    </AccountPage>
  );
}

function TokensBody({
  compact,
  frame,
  tokens,
  terminals,
  namespaces,
  dialog,
  proof,
  offline,
  feedback,
  reference,
  hideHeaderAction,
  returnFocusRef,
  onOpenCreate,
  onOpenDetail,
  onOpenEnd,
  onClose,
  onBackToForm,
  onSubmit,
  onVerifyPassword,
  onEnd,
  onDismissSecret,
}: Omit<TokensViewProps, "state" | "onRetry" | "onBack" | "guardChange"> & {
  offline: boolean;
}) {
  const t = useTranslations();
  const newButton = useRef<HTMLButtonElement | null>(null);
  const [referenceOpen, setReferenceOpen] = useState(false);
  const agentsHref = useAccountDestination(
    frame,
    "my_agents",
    frame.personalLinks.agents,
  );
  const whollyEmpty = tokens.length === 0 && terminals.length === 0;
  const visibleDialog =
    offline && dialog?.kind !== "receipt" ? undefined : dialog;
  const detailToken =
    visibleDialog?.kind === "detail"
      ? tokens.find(({ id }) => id === visibleDialog.tokenId)
      : undefined;
  const endTarget =
    visibleDialog?.kind === "end"
      ? visibleDialog.targetKind === "token"
        ? tokens.find(({ id }) => id === visibleDialog.targetId)
        : terminals.find(({ id }) => id === visibleDialog.targetId)
      : undefined;

  return (
    <div
      className={styles.page}
      data-compact={compact || undefined}
      data-page-empty={whollyEmpty || undefined}
    >
      {compact && !whollyEmpty && (
        <div className={styles.phoneTop}>
          <p className={styles.phoneSubtitle}>
            {t("web.account.tokens.subtitle")}
          </p>
          {!offline && !hideHeaderAction && namespaces.length > 0 && (
            <Button
              ref={newButton}
              size="page-action"
              variant="primary"
              onClick={onOpenCreate}
            >
              {t("web.account.tokens.newToken")}
            </Button>
          )}
        </div>
      )}
      {feedback && (
        <p role="status" className={styles.feedback}>
          {feedback}
        </p>
      )}
      {whollyEmpty ? (
        <PageListState
          title={t("web.account.tokens.emptyTitle")}
          line={t("web.account.tokens.emptyLine")}
          action={
            offline || namespaces.length === 0
              ? undefined
              : {
                  label: t("web.account.tokens.newToken"),
                  onClick: onOpenCreate,
                }
          }
        />
      ) : (
        <div className={styles.groups}>
          <SettingsTray cardClassName={styles.trayCard}>
            {tokens.length === 0 ? (
              <p className={styles.empty}>
                {t("web.account.tokens.noTokensYet")}
              </p>
            ) : (
              <ul className={styles.list} role="list">
                {tokens.map((item) => {
                  const status = tokenStatus(t, item);
                  const access = t(
                    item.can === "read"
                      ? "web.account.tokens.rowAccess.read"
                      : "web.account.tokens.rowAccess.write",
                  );
                  const phoneSummary = t("web.account.tokens.phoneSummary", {
                    first: access,
                    second: item.lastUsedInline,
                  });
                  const canRevoke = !offline && !isEndedTokenState(item.state);
                  return (
                    <AccessRecordRow
                      key={item.id}
                      kind="token"
                      name={item.name}
                      meta={access}
                      lastUsed={item.lastUsed}
                      phoneSummary={phoneSummary}
                      status={status.label}
                      tone={status.tone}
                      reason={item.reason ?? undefined}
                      action={
                        <Menu presentation={compact ? "sheet" : "auto"}>
                          <MenuTrigger
                            render={
                              <IconButton
                                icon={MoreHorizontal}
                                label={t("web.account.tokens.rowActions", {
                                  name: item.name,
                                })}
                              />
                            }
                          />
                          <MenuContent align="end">
                            <MenuItem
                              onClick={() => {
                                onOpenDetail(item.id);
                              }}
                            >
                              {t("web.account.tokens.menu.details")}
                            </MenuItem>
                            {canRevoke && (
                              <MenuItem
                                variant="danger"
                                onClick={() => {
                                  onOpenEnd(item.id, "token");
                                }}
                              >
                                {t("web.account.tokens.menu.revoke")}
                              </MenuItem>
                            )}
                          </MenuContent>
                        </Menu>
                      }
                    />
                  );
                })}
              </ul>
            )}
          </SettingsTray>
          {terminals.length > 0 && (
            <section className={styles.section}>
              <h2 className={styles.sectionHeading}>
                {t("web.account.tokens.terminals")}
              </h2>
              <SettingsTray cardClassName={styles.trayCard}>
                <ul className={styles.list} role="list">
                  {terminals.map((item) => {
                    const phoneSummary = t("web.account.tokens.phoneSummary", {
                      first: item.namespace,
                      second: item.lastUsedInline,
                    });
                    return (
                      <AccessRecordRow
                        key={item.id}
                        kind="terminal"
                        name={item.name}
                        meta={item.namespace}
                        lastUsed={item.lastUsed}
                        phoneSummary={phoneSummary}
                        action={
                          !offline ? (
                            <Button
                              variant="secondary"
                              className={styles.signOutButton}
                              aria-label={t("web.account.tokens.signOutLabel", {
                                name: item.name,
                              })}
                              onClick={() => {
                                onOpenEnd(item.id, "terminal");
                              }}
                            >
                              {t("web.account.tokens.signOut")}
                            </Button>
                          ) : undefined
                        }
                      />
                    );
                  })}
                </ul>
              </SettingsTray>
            </section>
          )}
        </div>
      )}
      <div className={styles.footer}>
        <Disclosure
          open={referenceOpen}
          onOpenChange={setReferenceOpen}
          className={styles.referenceDisclosure}
        >
          <div className={styles.footerRow}>
            <DisclosureTrigger
              variant="inline"
              className={styles.referenceLink}
            >
              {t("web.account.tokens.reference.link")}
            </DisclosureTrigger>
            <p className={styles.agents}>
              {t("web.account.tokens.agentsNote")}
              {agentsHref && (
                <>
                  {" "}
                  <Link
                    variant="place"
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
                      frame.onNavigate(agentsHref);
                    }}
                  >
                    {t("web.account.tokens.myAgents")}
                  </Link>
                </>
              )}
            </p>
          </div>
          <DisclosurePanel className={styles.referencePanel}>
            <TokenReferenceBody actorExample={reference.actorExample} />
          </DisclosurePanel>
        </Disclosure>
      </div>
      {dialog?.kind === "create" && (
        <Activity mode={offline ? "hidden" : "visible"}>
          <TokenForm
            dialog={dialog}
            namespaces={namespaces}
            phone={compact}
            onSubmit={onSubmit}
            onClose={onClose}
          />
        </Activity>
      )}
      {dialog?.kind === "proof" && (
        <Activity mode={offline ? "hidden" : "visible"}>
          <TokenProofDialog
            dialog={dialog}
            namespaces={namespaces}
            phone={compact}
            proof={proof}
            onBack={() => {
              onBackToForm(dialog.draft);
            }}
            onClose={onClose}
            onSubmit={onVerifyPassword}
          />
        </Activity>
      )}
      {detailToken && (
        <TokenDetailDialog
          token={detailToken}
          phone={compact}
          canRevoke={!offline && !isEndedTokenState(detailToken.state)}
          onClose={onClose}
          onRevoke={() => {
            onOpenEnd(detailToken.id, "token");
          }}
        />
      )}
      {endTarget && (
        <ConfirmDialog
          open
          tone="danger"
          presentation={compact ? "sheet" : "dialog"}
          title={t.rich(
            endTarget.kind === "token"
              ? "web.account.tokens.revokeTitle"
              : "web.account.tokens.signOutTitle",
            { name: () => <bdi>{endTarget.name}</bdi> },
          )}
          description={t.rich(
            endTarget.kind === "token"
              ? "web.account.tokens.revokeDescription"
              : "web.account.tokens.signOutDescription",
            {
              reach: () => (
                <bdi>
                  {tokenReach(
                    endTarget,
                    t("web.account.tokens.unavailableSpace"),
                  )}
                </bdi>
              ),
            },
          )}
          confirmLabel={t(
            endTarget.kind === "token"
              ? "web.account.tokens.revokeConfirm"
              : "web.account.tokens.signOutConfirm",
          )}
          cancelLabel={t("web.account.tokens.form.cancel")}
          onConfirm={() => {
            onEnd(endTarget.id, endTarget.kind);
          }}
          onOpenChange={(open, details) => {
            if (!open && details.reason !== "action") onClose();
          }}
        />
      )}
      <SecretOnceField
        variant="token"
        presentation={compact ? "sheet" : "dialog"}
        secret={visibleDialog?.kind === "receipt" ? visibleDialog.secret : null}
        returnFocus={returnFocusRef ?? newButton}
        onDismiss={onDismissSecret}
      />
    </div>
  );
}
