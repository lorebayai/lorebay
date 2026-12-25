"use client";

import { useTranslations } from "#translator";
import { AccessRecordRow } from "@lorebay/ui/access-record-row";
import { foldLetters, useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { NoListMatches, PageListState } from "../../../../shell/state-view";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { FactList } from "@lorebay/ui/fact-list";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { SearchField } from "@lorebay/ui/search-field";
import {
  MaskedToken,
  SecretOnceField,
  type SecretOnceDismissal,
} from "@lorebay/ui/secret-once-field";
import { SettingsTray } from "@lorebay/ui/tray";
import { ChevronRight, Plus, X } from "lucide-react";
import { Activity, useId, useRef, type MouseEvent } from "react";
import {
  AccountPage,
  useAccountDestination,
  type AccountPageProps,
} from "../account-page";
import { TokenForm, TokenFreshSignIn, TokenReference } from "./token-dialogs";
import {
  tokenReach,
  tokenStateTone,
  type TokenAccess,
  type TokenDialog,
  type TokenDraft,
  type TokenRecord,
  type TokenNamespace,
} from "./token-model";
import styles from "./tokens-view.module.css";
import { isPlainLinkClick } from "../../../../shell/route-navigation";

export type TokensViewProps = AccountPageProps & {
  tokens: readonly Extract<TokenRecord, { kind: "token" }>[];
  terminals: readonly Extract<TokenRecord, { kind: "terminal" }>[];
  namespaces: readonly TokenNamespace[];
  selectedId?: string;
  dialog?: TokenDialog;
  search?: { query: string; onChange: (query: string) => void };
  feedback?: string;
  reference: { href?: string; actorExample: string };
  onSelect: (id?: string) => void;
  onOpen: (dialog: "create" | "reference" | "end") => void;
  onClose: () => void;
  onSubmit: (draft: TokenDraft) => void;
  onFreshSignIn: (draft: TokenDraft, code?: string) => void;
  onEnd: (id: string, kind: TokenRecord["kind"]) => void;
  onDismissSecret: (id: string, result: SecretOnceDismissal) => void;
};

const isolate = (value: string) => `\u2068${value}\u2069`;

function tokenStateLabel(
  t: Translate,
  state: Extract<TokenRecord, { kind: "token" }>["state"],
) {
  switch (state) {
    case "active":
      return t("web.account.tokens.states.active");
    case "expiring":
      return t("web.account.tokens.states.expiring");
    case "waiting":
      return t("web.account.tokens.states.waiting");
    case "held":
      return t("web.account.tokens.states.held");
    case "stopped":
      return t("web.account.tokens.states.stopped");
  }
}

function tokenAccessLabel(t: Translate, scope: TokenAccess) {
  return t(
    scope === "read"
      ? "web.account.tokens.access.read"
      : "web.account.tokens.access.write",
  );
}

function recordStatus(t: Translate, item: TokenRecord) {
  if (item.kind === "terminal")
    return { label: item.lastUsed, tone: "on" as const };
  const label = tokenStateLabel(t, item.state);
  const tone = tokenStateTone(item.state);
  if (item.state === "active" || item.state === "expiring")
    return {
      tone,
      label: t("web.account.tokens.stateStops", {
        state: label,
        date: item.expiry.label,
      }),
    };
  return { label, tone };
}

function RecordRow({
  item,
  opened,
  onOpen,
}: {
  item: TokenRecord;
  opened: boolean;
  onOpen: (event: MouseEvent<HTMLElement>) => void;
}) {
  const t = useTranslations();
  const isToken = item.kind === "token";
  const status = recordStatus(t, item);
  const reach = tokenReach(item);
  return (
    <AccessRecordRow
      kind={item.kind}
      name={item.name}
      description={
        isToken
          ? item.reason
            ? t("web.account.tokens.rowDescriptionReason", {
                reach: isolate(reach),
                access: item.scope,
                reason: isolate(item.reason),
              })
            : t("web.account.tokens.rowDescription", {
                reach: isolate(reach),
                access: item.scope,
              })
          : reach
      }
      status={status.label}
      tone={status.tone}
      expanded={opened}
      onClick={onOpen}
    />
  );
}

function RecordList({
  items,
  selectedId,
  onOpen,
}: {
  items: readonly TokenRecord[];
  selectedId?: string;
  onOpen: (id: string, event: MouseEvent<HTMLElement>) => void;
}) {
  return (
    <ul className={styles.list} role="list">
      {items.map((item) => (
        <RecordRow
          key={item.id}
          item={item}
          opened={selectedId === item.id}
          onOpen={(event) => {
            onOpen(item.id, event);
          }}
        />
      ))}
    </ul>
  );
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
          onOpen={(kind) => {
            if (kind === "reference") props.onOpen(kind);
            else guardChange(props.onOpen)(kind);
          }}
          onSubmit={guardChange(props.onSubmit)}
          onFreshSignIn={guardChange(props.onFreshSignIn)}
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
  selectedId,
  dialog,
  search,
  offline,
  feedback,
  reference,
  onSelect,
  onOpen,
  onClose,
  onSubmit,
  onFreshSignIn,
  onEnd,
  onDismissSecret,
}: Omit<TokensViewProps, "state" | "onRetry" | "onBack" | "guardChange"> & {
  offline: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  const paneTitle = useId();
  const newButton = useRef<HTMLElement | null>(null);
  const agentsHref = useAccountDestination(
    frame,
    "my_agents",
    frame.personalLinks.agents,
  );
  const referenceHref = useAccountDestination(
    frame,
    "api_reference",
    reference.href,
  );
  const opener = useRef<HTMLElement | null>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const selected =
    tokens.find(({ id }) => id === selectedId) ??
    terminals.find(({ id }) => id === selectedId);
  const token = selected?.kind === "token" ? selected : undefined;
  const visibleDialog =
    offline && dialog?.kind !== "receipt" && dialog?.kind !== "reference"
      ? undefined
      : dialog;
  const hasRawQuery = Boolean(search?.query.trim());
  const query = search ? foldLetters(search.query).trim() : "";
  const visible = [...tokens]
    .sort((a, b) => format.compare(a.expiry.date, b.expiry.date))
    .filter(
      (record) =>
        !hasRawQuery ||
        (Boolean(query) &&
          foldLetters(
            `${record.name} ${tokenReach(record)} ${record.reason ?? ""}`,
          ).includes(query)),
    );
  const confirm = visibleDialog?.kind === "end" && selected;
  const closePane = () => {
    onSelect(undefined);
    requestAnimationFrame(() => opener.current?.focus({ preventScroll: true }));
  };
  function openRecord(id: string, event: MouseEvent<HTMLElement>) {
    if (selectedId === id) {
      closePane();
      return;
    }
    opener.current = event.currentTarget;
    onSelect(id);
    requestAnimationFrame(() => {
      closeButton.current?.focus({ preventScroll: true });
    });
  }

  function openNew() {
    if (document.activeElement instanceof HTMLElement)
      newButton.current = document.activeElement;
    onOpen("create");
  }

  return (
    <div
      className={styles.page}
      data-compact={compact || undefined}
      onKeyDown={(event) => {
        if (
          event.key === "Escape" &&
          selected &&
          !visibleDialog &&
          !event.defaultPrevented
        )
          closePane();
      }}
    >
      <div className={styles.toolbar}>
        <Link
          className={styles.reference}
          href={referenceHref}
          render={referenceHref ? undefined : <button type="button" />}
          onClick={(event) => {
            if (referenceHref) {
              if (!isPlainLinkClick(event)) return;
              event.preventDefault();
            }
            onOpen("reference");
          }}
        >
          {t("web.account.tokens.reference.link")} <Icon icon={ChevronRight} />
        </Link>
        {!offline && tokens.length > 0 && (
          <Button
            size="page-action"
            variant={visibleDialog ? "secondary" : "primary"}
            leadingIcon={Plus}
            onClick={openNew}
          >
            {t("web.account.tokens.newToken")}
          </Button>
        )}
      </div>
      {feedback && (
        <p role="status" className={styles.feedback}>
          {feedback}
        </p>
      )}
      <div
        className={styles.collections}
        data-open={Boolean(selected) || undefined}
      >
        <div className={styles.groups}>
          <SettingsTray
            heading={t("web.account.tokens.personalTokens")}
            trayClassName={compact ? styles.flatTray : undefined}
          >
            {search && tokens.length > 0 && (
              <div className={styles.search}>
                <SearchField
                  data-section-search=""
                  label={t("web.account.tokens.findToken")}
                  placeholder={t("web.account.tokens.findToken")}
                  value={search.query}
                  onValueChange={search.onChange}
                  inputRef={searchInput}
                />
              </div>
            )}
            {tokens.length === 0 ? (
              <PageListState
                title={t("web.account.tokens.emptyTitle")}
                line={t("web.account.tokens.emptyLine")}
                action={
                  offline
                    ? undefined
                    : {
                        label: t("web.account.tokens.newToken"),
                        onClick: openNew,
                      }
                }
              />
            ) : visible.length > 0 ? (
              <RecordList
                items={visible}
                selectedId={selectedId}
                onOpen={openRecord}
              />
            ) : (
              <NoListMatches
                message={t("web.account.tokens.noMatch")}
                onClear={() => {
                  search?.onChange("");
                  searchInput.current?.focus();
                }}
              />
            )}
          </SettingsTray>
          <SettingsTray
            heading={t("web.account.tokens.terminals")}
            trayClassName={compact ? styles.flatTray : undefined}
          >
            {terminals.length ? (
              <RecordList
                items={terminals}
                selectedId={selectedId}
                onOpen={openRecord}
              />
            ) : (
              <p className={styles.empty}>
                {t("web.account.tokens.noTerminals", { brand: t("brand") })}
              </p>
            )}
          </SettingsTray>
          <p className={styles.agents}>
            {t("web.account.tokens.agentsNote")}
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
                    frame.onNavigate(agentsHref);
                  }}
                >
                  {t("web.account.tokens.myAgents")}{" "}
                  <Icon icon={ChevronRight} />
                </Link>
              </>
            )}
          </p>
        </div>
        {selected && (
          <Card
            className={styles.detail}
            render={<aside aria-labelledby={paneTitle} />}
          >
            <header className={styles.detailHead}>
              <div>
                <h2 id={paneTitle}>{selected.name}</h2>
                {token?.reason && (
                  <p className={styles.context}>{token.reason}</p>
                )}
              </div>
              <IconButton
                icon={X}
                label={t("web.account.tokens.closeDetails")}
                ref={closeButton}
                onClick={closePane}
              />
            </header>
            <FactList
              variant="credential"
              valueStyle="plain"
              facts={[
                {
                  label: t("web.account.tokens.facts.actsIn"),
                  value: tokenReach(selected),
                },
                ...(token
                  ? [
                      {
                        label: t("web.account.tokens.facts.can"),
                        value: tokenAccessLabel(t, token.scope),
                      },
                      {
                        label: t("web.account.tokens.facts.state"),
                        value: tokenStateLabel(t, token.state),
                      },
                      {
                        label: t("web.account.tokens.facts.expires"),
                        value: (
                          <time dateTime={token.expiry.date}>
                            {token.expiry.label}
                          </time>
                        ),
                      },
                      {
                        label: t("web.account.tokens.facts.madeIn"),
                        value: token.origin,
                      },
                      {
                        label: t("web.account.tokens.facts.token"),
                        value: <MaskedToken masked={token.masked} />,
                      },
                    ]
                  : []),
                {
                  label: t("web.account.tokens.facts.lastUsed"),
                  value: selected.lastUsed,
                },
              ]}
            />
            {!offline && (
              <footer className={styles.detailFoot}>
                <Button
                  variant="ghost"
                  size="page-action"
                  onClick={() => {
                    onOpen("end");
                  }}
                >
                  {t(
                    token
                      ? "web.account.tokens.revokeMore"
                      : "web.account.tokens.signOutMore",
                  )}
                </Button>
              </footer>
            )}
          </Card>
        )}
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
      {(dialog?.kind === "fresh" || dialog?.kind === "verify") && (
        <Activity mode={offline ? "hidden" : "visible"}>
          <TokenFreshSignIn
            key={dialog.kind}
            dialog={dialog}
            namespaces={namespaces}
            phone={compact}
            onClose={onClose}
            onContinue={onFreshSignIn}
          />
        </Activity>
      )}
      {visibleDialog?.kind === "reference" && (
        <TokenReference
          actorExample={reference.actorExample}
          phone={compact}
          onClose={onClose}
        />
      )}
      {confirm && (
        <ConfirmDialog
          open
          tone="danger"
          presentation={compact ? "full" : "dialog"}
          title={t.rich(
            token
              ? "web.account.tokens.revokeTitle"
              : "web.account.tokens.signOutTitle",
            { name: () => <bdi>{selected.name}</bdi> },
          )}
          description={t.rich(
            token
              ? "web.account.tokens.revokeDescription"
              : "web.account.tokens.signOutDescription",
            { reach: () => <bdi>{tokenReach(selected)}</bdi> },
          )}
          confirmLabel={t(
            token
              ? "web.account.tokens.revokeConfirm"
              : "web.account.tokens.signOutConfirm",
          )}
          cancelLabel={t(
            token
              ? "web.account.tokens.keepToken"
              : "web.account.tokens.keepSignedIn",
          )}
          onConfirm={() => {
            onEnd(selected.id, selected.kind);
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
        returnFocus={newButton}
        onDismiss={onDismissSecret}
      />
    </div>
  );
}
