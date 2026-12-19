"use client";

import { AccessRecordRow } from "@lorebay/ui/access-record-row";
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
  accessLabel,
  tokenReach,
  tokenState,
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

function recordStatus(item: TokenRecord) {
  if (item.kind === "terminal")
    return { label: item.lastUsed, tone: "on" as const };
  const state = tokenState(item.state);
  if (item.state === "active" || item.state === "expiring")
    return { ...state, label: `${state.label} · Stops ${item.expiry.label}` };
  return state;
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
  const isToken = item.kind === "token";
  const status = recordStatus(item);
  return (
    <AccessRecordRow
      kind={item.kind}
      name={item.name}
      description={
        isToken
          ? `${tokenReach(item)}, ${item.scope === "read" ? "read" : "read and write"}${item.reason ? ` · ${item.reason}` : ""}`
          : tokenReach(item)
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
  const query = search?.query.trim().toLocaleLowerCase();
  const visible = [...tokens]
    .sort((a, b) => a.expiry.date.localeCompare(b.expiry.date))
    .filter(
      (record) =>
        !query ||
        `${record.name} ${tokenReach(record)} ${record.reason ?? ""}`
          .toLocaleLowerCase()
          .includes(query),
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
          What a token can read and write <Icon icon={ChevronRight} />
        </Link>
        {!offline && tokens.length > 0 && (
          <Button
            size="page-action"
            variant={visibleDialog ? "secondary" : "primary"}
            leadingIcon={Plus}
            onClick={openNew}
          >
            New token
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
            heading="Personal tokens"
            trayClassName={compact ? styles.flatTray : undefined}
          >
            {search && tokens.length > 0 && (
              <div className={styles.search}>
                <SearchField
                  data-section-search=""
                  label="Find a token"
                  placeholder="Find a token"
                  value={search.query}
                  onValueChange={search.onChange}
                  inputRef={searchInput}
                />
              </div>
            )}
            {tokens.length === 0 ? (
              <PageListState
                title="No personal tokens yet"
                line="Tokens you create for your scripts appear here."
                action={
                  offline ? undefined : { label: "New token", onClick: openNew }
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
                message="No match"
                onClear={() => {
                  search?.onChange("");
                  searchInput.current?.focus();
                }}
              />
            )}
          </SettingsTray>
          <SettingsTray
            heading="Signed in on the command line"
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
                Terminals appear here when you sign them in to Lorebay.
              </p>
            )}
          </SettingsTray>
          <p className={styles.agents}>
            Agents don&apos;t use personal tokens; each agent signs in as
            itself.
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
                  My agents <Icon icon={ChevronRight} />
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
                label="Close details"
                ref={closeButton}
                onClick={closePane}
              />
            </header>
            <FactList
              variant="credential"
              valueStyle="plain"
              facts={[
                { label: "Acts in", value: tokenReach(selected) },
                ...(token
                  ? [
                      { label: "Can", value: accessLabel(token.scope) },
                      { label: "State", value: tokenState(token.state).label },
                      {
                        label: "Expires",
                        value: (
                          <time dateTime={token.expiry.date}>
                            {token.expiry.label}
                          </time>
                        ),
                      },
                      { label: "Made in", value: token.origin },
                      {
                        label: "Token",
                        value: <MaskedToken masked={token.masked} />,
                      },
                    ]
                  : []),
                { label: "Last used", value: selected.lastUsed },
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
                  {token ? "Revoke…" : "Sign out…"}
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
          title={
            token ? `Revoke ${selected.name}?` : `Sign out ${selected.name}?`
          }
          description={
            token
              ? `This token acts in ${tokenReach(selected)}. Its next call will be refused.`
              : `This terminal acts in ${tokenReach(selected)}. It will need to sign in again.`
          }
          confirmLabel={token ? "Revoke token" : "Sign out terminal"}
          cancelLabel={token ? "Keep token" : "Keep signed in"}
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
