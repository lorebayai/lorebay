"use client";

import { useTranslations } from "#translator";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";

import {
  connectionMissing,
  connectionMissingKey,
  isDroppedConnection,
  newIdempotencyKey,
  refusalText,
  signInUnreachableKey,
  type ActionResult,
} from "../../shell/action-result";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { OpenedSignal, Opening } from "../../shell/opening";
import {
  dropResume,
  freshSignInUrl,
  pruneResumes,
  resumeMaxAgeMs,
  saveResume,
  stripResumeParam,
} from "../../shell/resume";
import {
  initialCardState,
  type RuleStepUpCardState,
  type RuleStepUpModel,
  type RuleStepUpOpenChange,
  type RuleStepUpSignInNotice,
} from "../../views/spaces/requests/step-up/rule-step-up-model";
import { RuleStepUpView } from "../../views/spaces/requests/step-up/rule-step-up-view";
import {
  approveRuleAction,
  declineRuleAction,
  rereadRuleStepUpAction,
  type RuleStepUpActionOutcome,
} from "../actions/request-step-up";
import { networkResult } from "./network-result";
import {
  inspectRuleStepUpResume,
  matchesRuleStepUpScope,
  takeRuleStepUpResumes,
  type RuleStepUpResumeEntry,
  type RuleStepUpScope,
} from "./rule-step-up-resume";
import { usePhone } from "./use-phone";

function scopeOf(model: RuleStepUpModel): RuleStepUpScope {
  return {
    token: model.token,
    namespaceId: model.namespaceId,
    spaceId: model.spaceId,
    requestId: model.requestId,
  };
}

export function RequestStepUpClient({
  initial,
  webBase,
  viewerId,
  normalHref,
}: {
  initial: RuleStepUpModel;
  webBase: string;
  viewerId: string;
  normalHref?: string;
}) {
  const t = useTranslations();
  const phone = usePhone();
  const [model, setModel] = useState<RuleStepUpModel>(initial);
  const [ready, setReady] = useState(!normalHref);
  const [notFound, setNotFound] = useState(false);
  const [offline, setOffline] = useState(false);
  const [refreshFailed, setRefreshFailed] = useState(false);
  const [cards, setCards] = useState<Record<string, RuleStepUpCardState>>({});
  const [signInNotice, setSignInNotice] = useState<RuleStepUpSignInNotice>();
  const approveKeys = useRef(new Map<string, string>());
  const heldRetries = useRef(new Map<string, RuleStepUpResumeEntry>());
  const modelRef = useRef<RuleStepUpModel>(initial);
  const released = useMemo(() => new Set(model.released), [model.released]);
  const permissions = useMemo(
    () => new Set(model.navigation.permissions),
    [model.navigation.permissions],
  );
  const navigation = useMemo(
    () => ({
      released,
      namespace: model.namespaceSlug,
      permissions,
      restrictedTo: model.navigation.restrictedTo,
      spaces: model.navigation.spaces,
    }),
    [
      model.namespaceSlug,
      model.navigation.restrictedTo,
      model.navigation.spaces,
      permissions,
      released,
    ],
  );

  useEffect(() => {
    // Isolated browsers can open the page with navigator.onLine already false.
    const disconnected = () => {
      setOffline(true);
    };
    const connected = () => {
      setOffline(false);
    };
    window.addEventListener("offline", disconnected);
    window.addEventListener("online", connected);
    return () => {
      window.removeEventListener("offline", disconnected);
      window.removeEventListener("online", connected);
    };
  }, []);

  function updateCard(
    changeId: string,
    patch: (current: RuleStepUpCardState) => RuleStepUpCardState,
  ) {
    setCards((current) => ({
      ...current,
      [changeId]: patch(current[changeId] ?? initialCardState),
    }));
  }

  function applyReread(
    next: RuleStepUpModel,
    pressedId: string,
    pressedDetail?: string,
  ) {
    const previousById = new Map(
      modelRef.current.changes.map((item) => [item.id, item]),
    );
    modelRef.current = next;
    setRefreshFailed(false);
    setModel(next);
    setCards((current) => {
      const updated: Record<string, RuleStepUpCardState> = { ...current };
      for (const item of next.changes) {
        if (item.id === pressedId) {
          updated[item.id] = {
            ...initialCardState,
            ...(pressedDetail
              ? { refusal: { code: "changed", detail: pressedDetail } }
              : {}),
          };
          continue;
        }
        const prev = previousById.get(item.id);
        if (item.kind !== "open" || prev?.kind !== "open") {
          updated[item.id] = initialCardState;
          continue;
        }
        const revised = prev.hash !== item.hash;
        const rightsChanged =
          prev.canApprove !== item.canApprove ||
          prev.outdated !== item.outdated;
        if (revised || rightsChanged) {
          updated[item.id] = {
            ...initialCardState,
            ...(revised
              ? {
                  refusal: {
                    code: "changed",
                    detail: t("web.requestStepUp.dialog.revisedNotice"),
                  },
                }
              : {}),
          };
        }
      }
      return updated;
    });
  }

  function approveKeyFor(change: RuleStepUpOpenChange) {
    const key = `${change.id}:${change.hash}`;
    let idempotencyKey = approveKeys.current.get(key);
    if (!idempotencyKey) {
      idempotencyKey = newIdempotencyKey();
      approveKeys.current.set(key, idempotencyKey);
    }
    return idempotencyKey;
  }

  function showNotRecorded(changeId: string, mode: "idle" | "confirming") {
    updateCard(changeId, () => ({
      ...initialCardState,
      mode,
      refusal: {
        code: "not_recorded",
        detail: t("web.requestStepUp.dialog.approveUnavailable", {
          brand: t("brand"),
        }),
      },
    }));
  }

  function handleApprove(change: RuleStepUpOpenChange) {
    const current = cards[change.id] ?? initialCardState;
    if (current.pending || offline) return;
    const scope = scopeOf(modelRef.current);
    const retry = heldRetries.current.get(change.id);
    if (
      retry &&
      retry.hash === change.hash &&
      retry.viewerId === viewerId &&
      matchesRuleStepUpScope(retry, scope)
    ) {
      if (Date.now() - retry.made >= resumeMaxAgeMs) {
        heldRetries.current.delete(change.id);
        dropResume(retry.key);
        stripResumeParam();
        setSignInNotice(retry.sent ? "check_request_expired" : "too_long");
        // Keep the card pending until a read confirms whether a new attempt may start.
        updateCard(change.id, (state) => ({
          ...state,
          password: "",
          pending: true,
          refusal: undefined,
        }));
        void networkResult(() =>
          rereadRuleStepUpAction({
            token: modelRef.current.token,
            shown: [...retry.shown],
          }),
        ).then((reread) => {
          if (!reread.ok) {
            updateCard(change.id, (state) => ({
              ...state,
              pending: true,
              refusal: {
                code: "refresh_failed",
                detail: t("web.requestStepUp.dialog.refreshUnavailable"),
              },
            }));
            return;
          }
          if (!reread.value) {
            setNotFound(true);
            return;
          }
          applyReread(reread.value, change.id);
        });
        return;
      }
      setSignInNotice(undefined);
      updateCard(change.id, (state) => ({
        ...state,
        password: "",
        pending: true,
        refusal: undefined,
      }));
      void sendApproval(retry, { resumed: true });
      return;
    }

    heldRetries.current.delete(change.id);
    const password = current.needsPassword ? current.password : undefined;
    takeRuleStepUpResumes(scope);
    setSignInNotice(undefined);
    updateCard(change.id, (state) => ({
      ...state,
      password: "",
      pending: true,
      refusal: undefined,
    }));
    const shown = modelRef.current.changes.map((item) => item.id);
    void sendApproval(
      {
        action: "approveRule",
        key: newIdempotencyKey(),
        approveKey: approveKeyFor(change),
        ...scope,
        proposal: change.id,
        hash: change.hash,
        shown,
        viewerId,
        sent: false,
        made: Date.now(),
      },
      { password },
    );
  }

  async function sendApproval(
    attempt: RuleStepUpResumeEntry,
    { password, resumed }: { password?: string; resumed?: boolean },
  ) {
    const changeId = attempt.proposal;
    const shown = new Set([
      ...attempt.shown,
      ...modelRef.current.changes.map((item) => item.id),
      changeId,
    ]);
    let droppedConnection = false;
    let result: ActionResult<RuleStepUpActionOutcome>;
    try {
      result = await approveRuleAction({
        token: attempt.token,
        viewerId: attempt.viewerId,
        proposal: changeId,
        hash: attempt.hash,
        stepUpKey: attempt.key,
        approveKey: attempt.approveKey,
        shown: [...shown],
        ...(password ? { password } : {}),
        ...(resumed ? { resumed: true } : {}),
      });
    } catch (error) {
      if (!isDroppedConnection(error)) throw error;
      droppedConnection = true;
      result = {
        ok: false,
        code: "unavailable",
        detail: connectionMissing,
        messageKey: connectionMissingKey,
      };
    }
    const unknownOutcome =
      droppedConnection ||
      (!result.ok && result.messageKey === signInUnreachableKey) ||
      (result.ok && result.value.kind === "unknown_outcome");
    // Keep held keys only when no server answer was received, so reload/retry can replay safely.
    if (resumed && !unknownOutcome) {
      heldRetries.current.delete(changeId);
      dropResume(attempt.key);
      stripResumeParam();
    }

    if (!result.ok || result.value.kind === "unknown_outcome") {
      if (resumed && unknownOutcome) {
        heldRetries.current.set(changeId, attempt);
      }
      const fallback =
        resumed && unknownOutcome
          ? t("web.requestStepUp.dialog.approveUnknown", { brand: t("brand") })
          : t("web.requestStepUp.dialog.approveUnavailable", {
              brand: t("brand"),
            });
      updateCard(changeId, (state) => ({
        ...state,
        pending: false,
        password: "",
        refusal: {
          code: result.ok ? "unavailable" : result.code,
          detail:
            resumed && unknownOutcome
              ? fallback
              : result.ok
                ? fallback
                : (refusalText(t, result) ?? fallback),
        },
      }));
      return;
    }

    const outcome = result.value;
    switch (outcome.kind) {
      case "sign_in": {
        // A sign-in that came back and was not enough never leaves again by itself.
        if (resumed) {
          updateCard(changeId, () => initialCardState);
          setSignInNotice("cant_approve");
          return;
        }
        // Start the ten-minute window when the refusal arrives, not on the initial click.
        const held: RuleStepUpResumeEntry = {
          ...attempt,
          viewerId: outcome.viewerId,
          key: outcome.key,
          sent: false,
          made: Date.now(),
        };
        if (saveResume(held)) {
          window.location.assign(
            freshSignInUrl(webBase, { resumeKey: outcome.key }),
          );
        } else {
          showNotRecorded(changeId, "confirming");
        }
        return;
      }
      case "other_account":
        updateCard(changeId, () => initialCardState);
        setSignInNotice(
          resumed && attempt.sent ? "other_account_sent" : "other_account",
        );
        return;
      case "not_recorded":
        showNotRecorded(changeId, "idle");
        return;
      case "password":
        updateCard(changeId, (state) => ({
          ...state,
          mode: "confirming",
          needsPassword: true,
          password: "",
          pending: false,
          refusal: undefined,
        }));
        return;
      case "refused":
        updateCard(changeId, (state) => ({
          ...state,
          mode: "confirming",
          needsPassword: true,
          password: "",
          pending: false,
          refusal: {
            code: outcome.code,
            detail:
              outcome.detail ??
              t("web.requestStepUp.dialog.approveUnavailable", {
                brand: t("brand"),
              }),
            retryAtLabel: outcome.retryAtLabel,
          },
        }));
        return;
      case "changed":
        applyReread(outcome.page, changeId, outcome.detail);
        return;
      case "redirect":
        window.location.assign(outcome.href);
        return;
      case "refused_refresh_failed":
        // Keep decision controls disabled until reload replaces stale evidence.
        updateCard(changeId, (state) => ({
          ...state,
          pending: true,
          password: "",
          refusal: {
            code: "refresh_failed",
            detail:
              outcome.detail ??
              t("web.requestStepUp.dialog.refreshUnavailable"),
          },
        }));
        return;
      case "done":
        applyReread(outcome.page, changeId);
        return;
      case "recorded_refresh_failed":
        setRefreshFailed(true);
        updateCard(changeId, () => initialCardState);
        return;
      case "not_found":
        setNotFound(true);
        return;
      case "decline_refused":
        updateCard(changeId, (state) => ({ ...state, pending: false }));
        return;
    }
  }

  async function handleDeclineOrDismiss(
    change: RuleStepUpOpenChange,
    dismiss: boolean,
    selectedId: string | null,
    text?: string,
  ) {
    const current = cards[change.id] ?? initialCardState;
    if (current.pending || offline) return;
    setSignInNotice(undefined);
    updateCard(change.id, (state) => ({
      ...state,
      pending: true,
      refusal: undefined,
      declineError: undefined,
    }));

    const result = await networkResult(() =>
      declineRuleAction({
        token: model.token,
        proposal: change.id,
        hash: change.hash,
        idempotencyKey: newIdempotencyKey(),
        shown: modelRef.current.changes.map((item) => item.id),
        dismiss,
        selectedId,
        text,
      }),
    );

    if (!result.ok) {
      updateCard(change.id, (state) => ({
        ...state,
        pending: false,
        refusal: {
          code: result.code,
          detail:
            refusalText(t, result) ??
            t("web.requestStepUp.dialog.declineUnavailable", {
              brand: t("brand"),
            }),
        },
      }));
      return;
    }

    const outcome = result.value;
    switch (outcome.kind) {
      case "decline_refused":
        updateCard(change.id, (state) => ({
          ...state,
          mode: "declining",
          pending: false,
          declineError:
            refusalText(t, {
              detail: outcome.detail,
              messageKey: outcome.messageKey,
            }) ??
            t("web.requestStepUp.dialog.declineUnavailable", {
              brand: t("brand"),
            }),
        }));
        return;
      case "changed":
        applyReread(outcome.page, change.id, outcome.detail);
        return;
      case "done":
        applyReread(outcome.page, change.id);
        return;
      case "refused_refresh_failed":
        updateCard(change.id, (state) => ({
          ...state,
          pending: true,
          refusal: {
            code: "refresh_failed",
            detail:
              outcome.detail ??
              t("web.requestStepUp.dialog.refreshUnavailable"),
          },
        }));
        return;
      case "redirect":
        window.location.assign(outcome.href);
        return;
      case "recorded_refresh_failed":
        setRefreshFailed(true);
        updateCard(change.id, () => initialCardState);
        return;
      case "not_found":
        setNotFound(true);
        return;
      default:
        updateCard(change.id, (state) => ({ ...state, pending: false }));
        return;
    }
  }

  const runResume = useEffectEvent(() => {
    const scope = scopeOf(model);
    const params = new URL(window.location.href).searchParams;
    const isOpenStepUp =
      model.status === "pending" &&
      model.changes.some((item) => item.kind === "open");
    const open = new Set(
      model.changes
        .filter((item) => item.kind === "open")
        .map((item) => item.id),
    );
    const decided = new Set(
      model.changes
        .filter((item) => item.kind === "decided")
        .map((item) => item.id),
    );
    const key = params.get("resume");
    if (key === null) {
      const left = takeRuleStepUpResumes(scope).filter((entry) =>
        open.has(entry.proposal),
      );
      if (left.some((entry) => entry.sent)) {
        setSignInNotice(
          left.some(
            (entry) => entry.sent && Date.now() - entry.made >= resumeMaxAgeMs,
          )
            ? "check_request_expired"
            : "check_request",
        );
      } else if (left.length > 0) {
        setSignInNotice("unfinished");
      }
      setReady(true);
      pruneResumes();
      return;
    }

    const inspected = inspectRuleStepUpResume(key);
    if (inspected.kind === "missing") {
      if (normalHref && !isOpenStepUp) {
        window.location.replace(normalHref);
        return;
      }
      stripResumeParam();
      setSignInNotice("missing");
    } else if (inspected.kind === "expired") {
      stripResumeParam();
      const { entry } = inspected;
      if (!matchesRuleStepUpScope(entry, scope)) {
        if (normalHref && !isOpenStepUp) {
          window.location.replace(normalHref);
          return;
        }
        setSignInNotice("missing");
      } else if (entry.viewerId !== viewerId) {
        setSignInNotice(entry.sent ? "other_account_sent" : "other_account");
      } else if (entry.sent) {
        if (!decided.has(entry.proposal)) {
          setSignInNotice("check_request_expired");
        }
      } else {
        setSignInNotice("too_long");
      }
    } else {
      const { entry } = inspected;
      if (!matchesRuleStepUpScope(entry, scope)) {
        dropResume(entry.key);
        stripResumeParam();
        if (normalHref && !isOpenStepUp) {
          window.location.replace(normalHref);
          return;
        }
        setSignInNotice("missing");
      } else if (entry.viewerId !== viewerId) {
        dropResume(entry.key);
        stripResumeParam();
        setSignInNotice(entry.sent ? "other_account_sent" : "other_account");
      } else {
        // Persist `sent` before dispatch so any reload treats the outcome as unknown.
        const sentEntry: RuleStepUpResumeEntry = { ...entry, sent: true };
        saveResume(sentEntry);
        heldRetries.current.set(entry.proposal, sentEntry);
        updateCard(entry.proposal, () => ({
          ...initialCardState,
          mode: "confirming",
          pending: true,
        }));
        void sendApproval(sentEntry, { resumed: true });
      }
    }
    setReady(true);
    pruneResumes();
  });

  useEffect(() => {
    const timer = setTimeout(() => {
      runResume();
    });
    return () => {
      clearTimeout(timer);
    };
  }, []);

  if (notFound) {
    return <AddressStateView state="unknown" outside="decision" />;
  }

  if (!ready) return null;

  return (
    <>
      <Opening
        namespace={model.namespaceId}
        space={model.spaceId}
        object={{ kind: "request", id: model.requestId }}
        base={webBase}
        released={released}
      />
      {model.waitsOnReader && (
        <OpenedSignal
          namespace={model.namespaceId}
          request={model.requestId}
          base={webBase}
          released={released}
        />
      )}
      <RuleStepUpView
        model={model}
        webBase={webBase}
        phone={phone}
        online={!offline}
        refreshFailed={refreshFailed}
        signInNotice={signInNotice}
        cards={cards}
        navigation={navigation}
        onRetryOnline={() => {
          setOffline(!navigator.onLine);
        }}
        onReload={() => {
          window.location.reload();
        }}
        onOpenConfirm={(changeId) => {
          updateCard(changeId, () => ({
            ...initialCardState,
            mode: "confirming",
          }));
        }}
        onCloseConfirm={(changeId) => {
          const retry = heldRetries.current.get(changeId);
          if (retry) {
            heldRetries.current.delete(changeId);
            dropResume(retry.key);
            stripResumeParam();
          }
          updateCard(changeId, () => initialCardState);
        }}
        onPasswordChange={(changeId, password) => {
          updateCard(changeId, (state) => ({ ...state, password }));
        }}
        onApprove={handleApprove}
        onOpenDecline={(changeId) => {
          updateCard(changeId, () => ({
            ...initialCardState,
            mode: "declining",
          }));
        }}
        onCloseDecline={(changeId) => {
          updateCard(changeId, () => initialCardState);
        }}
        onClearDeclineError={(changeId) => {
          updateCard(changeId, (state) => ({
            ...state,
            declineError: undefined,
          }));
        }}
        onDecline={(change, _reason, value: ReasonFieldValue) => {
          void handleDeclineOrDismiss(
            change,
            false,
            value.selectedId,
            value.text,
          );
        }}
        onDismiss={(change) => {
          void handleDeclineOrDismiss(change, true, null);
        }}
      />
    </>
  );
}

/** A held approval that came back to an account which can't open the request. */
export function RequestStepUpLost({
  token,
  viewerId,
}: {
  token: string;
  viewerId: string;
}) {
  const t = useTranslations();
  const [note, setNote] = useState<"other_account" | "other_account_sent">();
  const readHeld = useEffectEvent(() => {
    const key = new URL(window.location.href).searchParams.get("resume");
    if (key === null) return;
    const inspected = inspectRuleStepUpResume(key);
    if (inspected.kind === "missing" || inspected.entry.token !== token) {
      return;
    }
    if (inspected.kind === "valid") dropResume(key);
    stripResumeParam();
    if (inspected.entry.viewerId !== viewerId) {
      setNote(inspected.entry.sent ? "other_account_sent" : "other_account");
    }
  });
  useEffect(() => {
    const timer = setTimeout(() => {
      readHeld();
    });
    return () => {
      clearTimeout(timer);
    };
  }, []);

  return (
    <AddressStateView
      state="unknown"
      outside="decision"
      note={
        note === "other_account"
          ? t("web.requestStepUp.dialog.signInOtherAccount")
          : note === "other_account_sent"
            ? t("web.requestStepUp.dialog.signInOtherAccountSent")
            : undefined
      }
    />
  );
}
