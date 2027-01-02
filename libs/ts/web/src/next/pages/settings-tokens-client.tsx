"use client";

import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { OnceToken } from "@lorebay/ui/secret-once-field";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { WebMessageKey } from "../../../messages";
import { routePath } from "../../routes";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import {
  dropResume,
  freshSignInUrl,
  readResume,
  saveResume,
  stripResumeParam,
  type ResumeEntryBase,
} from "../../shell/resume";
import type {
  TokensPageData,
  TokensPageNamespace,
  TokensPageTerminal,
  TokensPageToken,
} from "../../server/settings-tokens";
import { formatTokenSummary } from "../../views/account/accounts/tokens/token-dialogs";
import type {
  TokenDialog,
  TokenDraft,
  TokenGrant,
  TokenNamespace,
  TokenRecord,
} from "../../views/account/accounts/tokens/token-model";
import { TokensView } from "../../views/account/accounts/tokens/tokens-view";
import {
  createTokenAction,
  revokeTokenAction,
  signOutCliAction,
  verifyAndCreateTokenAction,
} from "../actions/settings-tokens";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";
import styles from "../../views/account/accounts/tokens/tokens-view.module.css";

const msPerDay = 86_400_000;

type TokenResumeEntry = ResumeEntryBase & {
  action: "create_token";
  viewerId: string;
  draft: TokenDraft;
  idempotencyKey: string;
};

function isTokenResume(
  raw: unknown,
  expectedKey: string,
): raw is TokenResumeEntry {
  if (!raw || typeof raw !== "object") return false;
  const entry = raw as Record<string, unknown>;
  const draft = entry.draft;
  if (!draft || typeof draft !== "object") return false;
  const fields = draft as Record<string, unknown>;
  return (
    entry.action === "create_token" &&
    entry.key === expectedKey &&
    typeof entry.made === "number" &&
    typeof entry.viewerId === "string" &&
    typeof entry.idempotencyKey === "string" &&
    typeof fields.name === "string" &&
    typeof fields.namespaceId === "string" &&
    typeof fields.spaceId === "string" &&
    (fields.can === "read" || fields.can === "read-write") &&
    (fields.expires === "7d" ||
      fields.expires === "30d" ||
      fields.expires === "90d" ||
      fields.expires === "365d")
  );
}

function dayDiff(fromDay: string, toDay: string): number {
  const [fy, fm, fd] = fromDay.split("-").map(Number);
  const [ty, tm, td] = toDay.split("-").map(Number);
  const fromUtc = Date.UTC(fy ?? 1970, (fm ?? 1) - 1, fd ?? 1);
  const toUtc = Date.UTC(ty ?? 1970, (tm ?? 1) - 1, td ?? 1);
  return Math.round((toUtc - fromUtc) / msPerDay);
}

function sameInstant(left: string, right: string): boolean {
  const a = Date.parse(left);
  const b = Date.parse(right);
  return Number.isFinite(a) && Number.isFinite(b) && a === b;
}

function formatLastUsed(
  t: Translate,
  format: ReturnType<typeof formats>,
  lastUsedAt: string,
  nowMs: number,
  neverUsed: boolean,
): { label: string; inline: string } {
  if (neverUsed) {
    return {
      label: t("web.account.tokens.neverUsed"),
      inline: t("web.account.tokens.neverUsedInline"),
    };
  }
  const today = format.isoDay(nowMs);
  const target = format.isoDay(lastUsedAt);
  if (target === today) {
    return {
      label: t("web.account.tokens.usedToday"),
      inline: t("web.account.tokens.usedTodayInline"),
    };
  }
  const date = format.date(lastUsedAt, nowMs);
  return {
    label: t("web.account.tokens.usedOn", { date }),
    inline: t("web.account.tokens.usedOnInline", { date }),
  };
}

function toViewNamespace(
  ns: TokensPageNamespace,
  overrides: ReadonlyMap<string, string>,
): TokenNamespace {
  const orgOverride = overrides.get(ns.id);
  return {
    id: ns.id,
    name: ns.name,
    kind: ns.kind,
    readOnly: ns.readOnly || orgOverride !== undefined,
    readOnlyReason: orgOverride,
    spaces: ns.spaces.map((space) => {
      const spaceOverride = overrides.get(`${ns.id}:${space.id}`);
      return {
        id: space.id,
        name: space.name,
        readOnly: space.readOnly || spaceOverride !== undefined,
        readOnlyReason: spaceOverride,
      };
    }),
  };
}

function toViewToken(
  token: TokensPageToken,
  t: Translate,
  format: ReturnType<typeof formats>,
  nowMs: number,
): Extract<TokenRecord, { kind: "token" }> {
  const neverUsed = sameInstant(token.lastUsedAt, token.createdAt);
  const used = formatLastUsed(t, format, token.lastUsedAt, nowMs, neverUsed);
  const today = format.isoDay(nowMs);
  const expiresDay = format.isoDay(token.expiresAt);
  return {
    kind: "token",
    id: token.id,
    name: token.name,
    namespaceId: token.namespaceId,
    namespace: token.namespaceName,
    spaceId: token.spaceId,
    space: token.spaceName,
    can: token.can,
    state: token.state,
    reason: token.reason,
    createdAt: token.createdAt,
    createdLabel: format.date(token.createdAt, nowMs),
    expiresAt: token.expiresAt,
    expiresLabel: format.date(token.expiresAt, nowMs),
    daysLeft: dayDiff(today, expiresDay),
    lastUsed: used.label,
    lastUsedInline: used.inline,
    neverUsed,
    current: token.current,
  };
}

function toViewTerminal(
  terminal: TokensPageTerminal,
  t: Translate,
  format: ReturnType<typeof formats>,
  nowMs: number,
): Extract<TokenRecord, { kind: "terminal" }> {
  // Fresh CLI sign-ins start with equal timestamps right after login, so never label them unused.
  const used = formatLastUsed(t, format, terminal.lastUsedAt, nowMs, false);
  return {
    kind: "terminal",
    id: terminal.id,
    name: terminal.device,
    namespaceId: terminal.namespaceId,
    namespace: terminal.namespaceName,
    createdAt: terminal.createdAt,
    createdLabel: format.date(terminal.createdAt, nowMs),
    lastUsed: used.label,
    lastUsedInline: used.inline,
    current: terminal.current,
  };
}

function defaultDraft(
  namespaces: readonly TokensPageNamespace[],
  preferredId: string,
): TokenDraft {
  const selected =
    namespaces.find((item) => item.id === preferredId) ?? namespaces[0];
  return {
    name: "",
    namespaceId: selected?.id ?? "",
    spaceId: "",
    can: "read",
    expires: "30d",
  };
}

function actionErrorText(
  t: Translate,
  result: {
    code: string;
    detail?: string;
    messageKey?: WebMessageKey;
  },
  fallbackKey:
    | "web.account.tokens.feedback.createFailed"
    | "web.account.tokens.feedback.revokeFailed"
    | "web.account.tokens.feedback.signOutFailed"
    | "web.account.tokens.feedback.signInFailed",
): string {
  return refusalText(t, result) ?? t(fallbackKey);
}

export function SettingsTokensClient({
  viewerId,
  title,
  data,
}: {
  viewerId: string;
  title: string;
  data: TokensPageData;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const refresh = useAppRefresh();
  const format = useMemo(
    () => formats(locale, data.timeZone),
    [locale, data.timeZone],
  );
  const nowMs = Date.parse(data.readAt);
  const returnPath = routePath("settings_tokens");

  const [dialog, setDialog] = useState<TokenDialog | undefined>();
  const [feedback, setFeedback] = useState<string | undefined>();
  const [readOnlyOverrides, setReadOnlyOverrides] = useState<
    ReadonlyMap<string, string>
  >(() => new Map());
  const [googleHref, setGoogleHref] = useState<string | undefined>();

  const pendingKey = useRef<string | null>(null);
  const activeResumeKey = useRef<string | null>(null);
  const createInFlight = useRef(false);
  const receiptOpen = useRef(false);
  const desktopNewButton = useRef<HTMLButtonElement | null>(null);
  const webBaseRef = useRef("");
  const currentNamespaceIdRef = useRef("");
  const resumedOnce = useRef(false);

  const namespaces = useMemo(
    () => data.namespaces.map((ns) => toViewNamespace(ns, readOnlyOverrides)),
    [data.namespaces, readOnlyOverrides],
  );
  const tokens = useMemo(
    () => data.tokens.map((item) => toViewToken(item, t, format, nowMs)),
    [data.tokens, t, format, nowMs],
  );
  const terminals = useMemo(
    () => data.terminals.map((item) => toViewTerminal(item, t, format, nowMs)),
    [data.terminals, t, format, nowMs],
  );
  const whollyEmpty = tokens.length === 0 && terminals.length === 0;

  const clearResume = useCallback(() => {
    if (activeResumeKey.current) {
      dropResume(activeResumeKey.current);
      activeResumeKey.current = null;
    }
    setGoogleHref(undefined);
  }, []);

  const holdResume = useCallback(
    (draft: TokenDraft, idempotencyKey: string): string | null => {
      const key = activeResumeKey.current ?? newIdempotencyKey();
      const entry: TokenResumeEntry = {
        action: "create_token",
        key,
        made: Date.now(),
        viewerId,
        draft,
        idempotencyKey,
      };
      const saved = saveResume(entry);
      if (!saved) return null;
      activeResumeKey.current = key;
      return key;
    },
    [viewerId],
  );

  const handleCreated = useCallback(
    (
      draft: TokenDraft,
      created: {
        outcome: "done" | "waiting";
        token: { id: string; name: string; can: TokenGrant };
        secret?: string;
      },
    ) => {
      clearResume();
      pendingKey.current = null;
      if (created.secret) {
        const secret: OnceToken = {
          id: created.token.id,
          name: created.token.name,
          organization: "",
          scope: draft.can,
          expires: draft.expires,
          value: created.secret,
          summary: formatTokenSummary(t, draft, namespaces, "receipt"),
        };
        receiptOpen.current = true;
        setDialog({ kind: "receipt", secret });
      } else {
        setDialog(undefined);
        setFeedback(
          t(
            created.outcome === "waiting"
              ? "web.account.tokens.feedback.createdWaitingNoSecret"
              : "web.account.tokens.feedback.createdNoSecret",
            { name: created.token.name },
          ),
        );
      }
      refresh();
    },
    [clearResume, namespaces, refresh, t],
  );

  const sendCreate = useCallback(
    async (draft: TokenDraft, explicitKey?: string) => {
      if (createInFlight.current || receiptOpen.current) {
        return;
      }
      createInFlight.current = true;
      const idempotencyKey =
        explicitKey ?? pendingKey.current ?? newIdempotencyKey();
      pendingKey.current = idempotencyKey;
      setFeedback(undefined);
      setDialog({ kind: "create", draft, busy: true });

      try {
        const result = await networkResult(() =>
          createTokenAction({
            viewerId,
            idempotencyKey,
            returnPath,
            namespaceId: draft.namespaceId,
            spaceId: draft.spaceId || null,
            name: draft.name,
            can: draft.can,
            expires: draft.expires,
          }),
        );

        if (result.ok) {
          handleCreated(draft, result.value);
          return;
        }

        if (result.code === "session.fresh_sign_in_required") {
          if (data.proof.canVerifyPassword) {
            const resumeKey = holdResume(draft, idempotencyKey);
            setGoogleHref(
              data.proof.googleProvider && resumeKey && webBaseRef.current
                ? freshSignInUrl(webBaseRef.current, {
                    resumeKey,
                    purpose: "token",
                  })
                : undefined,
            );
            setDialog({ kind: "proof", draft });
            return;
          }
          const resumeKey = holdResume(draft, idempotencyKey);
          if (resumeKey && webBaseRef.current) {
            window.location.assign(
              freshSignInUrl(webBaseRef.current, {
                resumeKey,
                purpose: "token",
              }),
            );
            return;
          }
          setDialog({
            kind: "create",
            draft,
            error: actionErrorText(
              t,
              result,
              "web.account.tokens.feedback.createFailed",
            ),
          });
          return;
        }

        if (result.code === "token.viewer_read_only") {
          pendingKey.current = null;
          const key = draft.spaceId
            ? `${draft.namespaceId}:${draft.spaceId}`
            : draft.namespaceId;
          const reason =
            result.detail ?? t("web.account.tokens.form.readOnlyFallback");
          setReadOnlyOverrides((prev) => {
            const next = new Map(prev);
            next.set(key, reason);
            return next;
          });
          setDialog({
            kind: "create",
            draft: { ...draft, can: "read" },
            error: reason,
          });
          return;
        }

        if (result.code !== "unavailable") {
          pendingKey.current = null;
        }
        setDialog({
          kind: "create",
          draft,
          error: actionErrorText(
            t,
            result,
            "web.account.tokens.feedback.createFailed",
          ),
        });
      } finally {
        createInFlight.current = false;
      }
    },
    [
      data.proof.canVerifyPassword,
      data.proof.googleProvider,
      handleCreated,
      holdResume,
      returnPath,
      t,
      viewerId,
    ],
  );

  const sendVerifyPassword = useCallback(
    async (draft: TokenDraft, password: string) => {
      if (createInFlight.current || receiptOpen.current) {
        return;
      }
      createInFlight.current = true;
      const idempotencyKey = pendingKey.current ?? newIdempotencyKey();
      pendingKey.current = idempotencyKey;
      setDialog({ kind: "proof", draft, busy: true });

      try {
        const resumeKey =
          activeResumeKey.current ?? holdResume(draft, idempotencyKey);
        const result = await networkResult(() =>
          verifyAndCreateTokenAction({
            viewerId,
            idempotencyKey,
            returnPath,
            namespaceId: draft.namespaceId,
            spaceId: draft.spaceId || null,
            name: draft.name,
            can: draft.can,
            expires: draft.expires,
            password,
            ...(resumeKey ? { resumeKey } : {}),
          }),
        );

        if (result.ok) {
          handleCreated(draft, result.value);
          return;
        }

        if (result.code === "session.second_step_required") {
          if (webBaseRef.current) {
            const base = webBaseRef.current.replace(/\/+$/u, "");
            const nextUrl = new URL(base + returnPath);
            if (resumeKey) nextUrl.searchParams.set("resume", resumeKey);
            const secondStep = new URL(base + routePath("second_step"));
            secondStep.searchParams.set(
              "next",
              `${nextUrl.pathname}${nextUrl.search}`,
            );
            window.location.assign(secondStep.href);
            return;
          }
        }

        if (result.code === "token.viewer_read_only") {
          pendingKey.current = null;
          const key = draft.spaceId
            ? `${draft.namespaceId}:${draft.spaceId}`
            : draft.namespaceId;
          const reason =
            result.detail ?? t("web.account.tokens.form.readOnlyFallback");
          setReadOnlyOverrides((prev) => {
            const next = new Map(prev);
            next.set(key, reason);
            return next;
          });
          setDialog({
            kind: "create",
            draft: { ...draft, can: "read" },
            error: reason,
          });
          return;
        }

        if (
          ("stage" in result && result.stage === "create") ||
          result.code === "token.name_taken" ||
          result.code === "token.expiry_too_long"
        ) {
          if (result.code !== "unavailable") {
            pendingKey.current = null;
          }
          setDialog({
            kind: "create",
            draft,
            error: actionErrorText(
              t,
              result,
              "web.account.tokens.feedback.createFailed",
            ),
          });
          return;
        }

        setDialog({
          kind: "proof",
          draft,
          error: actionErrorText(
            t,
            result,
            "web.account.tokens.feedback.signInFailed",
          ),
        });
      } finally {
        createInFlight.current = false;
      }
    },
    [handleCreated, holdResume, returnPath, t, viewerId],
  );

  const sendEnd = useCallback(
    async (id: string, kind: TokenRecord["kind"]) => {
      const target =
        kind === "token"
          ? data.tokens.find((item) => item.id === id)
          : data.terminals.find((item) => item.id === id);
      setDialog(undefined);
      if (!target) return;

      const idempotencyKey = newIdempotencyKey();
      const result =
        kind === "token"
          ? await networkResult(() =>
              revokeTokenAction({
                viewerId,
                idempotencyKey,
                returnPath,
                namespaceId: target.namespaceId,
                tokenId: target.id,
              }),
            )
          : await networkResult(() =>
              signOutCliAction({
                viewerId,
                idempotencyKey,
                returnPath,
                namespaceId: target.namespaceId,
                cliSignInId: target.id,
              }),
            );

      if (!result.ok) {
        setFeedback(
          actionErrorText(
            t,
            result,
            kind === "token"
              ? "web.account.tokens.feedback.revokeFailed"
              : "web.account.tokens.feedback.signOutFailed",
          ),
        );
        return;
      }

      const label =
        kind === "token"
          ? (target as TokensPageToken).name
          : (target as TokensPageTerminal).device;
      setFeedback(
        t(
          kind === "token"
            ? "web.account.tokens.feedback.revoked"
            : "web.account.tokens.feedback.signedOut",
          { name: label },
        ),
      );
      refresh();
    },
    [data.terminals, data.tokens, refresh, returnPath, t, viewerId],
  );

  useEffect(() => {
    if (resumedOnce.current) return;
    const key = new URL(window.location.href).searchParams.get("resume");
    if (!key) return;
    resumedOnce.current = true;
    const entry = readResume(key, isTokenResume);
    dropResume(key);
    stripResumeParam();
    if (!entry || entry.viewerId !== viewerId) return;
    queueMicrotask(() => {
      void sendCreate(entry.draft, entry.idempotencyKey);
    });
  }, [sendCreate, viewerId]);

  const openCreate = useCallback(() => {
    if (createInFlight.current || receiptOpen.current) {
      return;
    }
    clearResume();
    pendingKey.current = newIdempotencyKey();
    setFeedback(undefined);
    setDialog({
      kind: "create",
      draft: defaultDraft(data.namespaces, currentNamespaceIdRef.current),
    });
  }, [clearResume, data.namespaces]);

  const closeDialog = useCallback(() => {
    if (createInFlight.current) return;
    clearResume();
    pendingKey.current = null;
    setDialog(undefined);
  }, [clearResume]);

  const canCreate = namespaces.length > 0;

  return (
    <PersonalSection
      title={title}
      width="list"
      description={
        whollyEmpty ? undefined : (
          <span className={styles.desktopDescription}>
            {t("web.account.tokens.subtitle")}
          </span>
        )
      }
      headerAction={({ compact }) =>
        compact || whollyEmpty || !canCreate ? undefined : (
          <Button
            ref={desktopNewButton}
            variant="primary"
            size="page-action"
            onClick={openCreate}
          >
            {t("web.account.tokens.newToken")}
          </Button>
        )
      }
    >
      {({ compact, offline, frame, guardChange, webBase }) => {
        webBaseRef.current = webBase;
        currentNamespaceIdRef.current = frame.namespace.id;
        return (
          <TokensView
            frame={frame}
            compact={compact}
            guardChange={guardChange}
            state={offline ? "offline" : "ready"}
            tokens={tokens}
            terminals={terminals}
            namespaces={namespaces}
            dialog={dialog}
            proof={{
              recoveryHref: data.proof.recoveryHref,
              googleHref,
            }}
            feedback={feedback}
            returnFocusRef={compact ? undefined : desktopNewButton}
            reference={{
              actorExample: t("web.account.tokens.reference.actorExample", {
                person: frame.viewer.name,
                token: "weekly-report",
              }),
            }}
            onRetry={() => {
              refresh();
            }}
            onBack={() => {
              refresh();
            }}
            onOpenCreate={openCreate}
            onOpenDetail={(tokenId) => {
              setDialog({ kind: "detail", tokenId });
            }}
            onOpenEnd={(targetId, targetKind) => {
              setDialog({ kind: "end", targetId, targetKind });
            }}
            onClose={closeDialog}
            onBackToForm={(draft) => {
              if (createInFlight.current) return;
              clearResume();
              setDialog({ kind: "create", draft });
            }}
            onSubmit={(draft) => {
              void sendCreate(draft);
            }}
            onVerifyPassword={(draft, password) => {
              void sendVerifyPassword(draft, password);
            }}
            onEnd={(id, kind) => {
              void sendEnd(id, kind);
            }}
            onDismissSecret={() => {
              receiptOpen.current = false;
              setDialog(undefined);
            }}
          />
        );
      }}
    </PersonalSection>
  );
}
