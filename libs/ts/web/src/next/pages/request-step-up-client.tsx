"use client";

import { useTranslations } from "#translator";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";

import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { OpenedSignal, Opening } from "../../shell/opening";
import {
  freshSignInUrl,
  pruneResumes,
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
} from "../actions/request-step-up";
import { networkResult } from "./network-result";
import {
  readRuleStepUpResume,
  takeRuleStepUpResumes,
  type RuleStepUpResumeEntry,
} from "./rule-step-up-resume";
import { usePhone } from "./use-phone";

export function RequestStepUpClient({
  initial,
  webBase,
  viewerId,
}: {
  initial: RuleStepUpModel;
  webBase: string;
  viewerId: string;
}) {
  const t = useTranslations();
  const phone = usePhone();
  const [model, setModel] = useState<RuleStepUpModel>(initial);
  const [notFound, setNotFound] = useState(false);
  const [offline, setOffline] = useState(false);
  const [refreshFailed, setRefreshFailed] = useState(false);
  const [cards, setCards] = useState<Record<string, RuleStepUpCardState>>({});
  const [signInNotice, setSignInNotice] = useState<RuleStepUpSignInNotice>();
  const approveKeys = useRef(new Map<string, string>());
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
    // Back from sign-in can restore the page with its approval still pending.
    const restored = (event: PageTransitionEvent) => {
      if (event.persisted) window.location.reload();
    };
    window.addEventListener("offline", disconnected);
    window.addEventListener("online", connected);
    window.addEventListener("pageshow", restored);
    return () => {
      window.removeEventListener("offline", disconnected);
      window.removeEventListener("online", connected);
      window.removeEventListener("pageshow", restored);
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
                    detail: t("web.requests.stepUp.revisedNotice"),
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
        detail: t("web.requests.stepUp.approveUnavailable", {
          brand: t("brand"),
        }),
      },
    }));
  }

  function handleApprove(change: RuleStepUpOpenChange) {
    const current = cards[change.id] ?? initialCardState;
    if (current.pending || offline) return;
    const password = current.needsPassword ? current.password : undefined;
    takeRuleStepUpResumes(model.token);
    setSignInNotice(undefined);
    updateCard(change.id, (state) => ({
      ...state,
      password: "",
      pending: true,
      refusal: undefined,
    }));
    void sendApproval(
      {
        action: "approveRule",
        key: newIdempotencyKey(),
        approveKey: approveKeyFor(change),
        token: model.token,
        proposal: change.id,
        hash: change.hash,
        viewerId,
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
      ...modelRef.current.changes.map((item) => item.id),
      changeId,
    ]);
    const result = await networkResult(() =>
      approveRuleAction({
        token: attempt.token,
        viewerId: attempt.viewerId,
        proposal: changeId,
        hash: attempt.hash,
        stepUpKey: attempt.key,
        approveKey: attempt.approveKey,
        shown: [...shown],
        ...(password ? { password } : {}),
      }),
    );
    // Unanswered, the held call stays, so a reload sends it again under its keys.
    if (resumed && (result.ok || result.code !== "unavailable")) {
      takeRuleStepUpResumes(attempt.token);
      stripResumeParam();
    }

    if (!result.ok) {
      updateCard(changeId, (state) => ({
        ...state,
        pending: false,
        password: "",
        refusal: {
          code: result.code,
          detail:
            refusalText(t, result) ??
            t("web.requests.stepUp.approveUnavailable", { brand: t("brand") }),
        },
      }));
      return;
    }

    const outcome = result.value;
    switch (outcome.kind) {
      case "sign_in":
        // A sign-in that came back and was not enough never leaves again by itself.
        if (resumed) {
          updateCard(changeId, () => initialCardState);
          setSignInNotice("cant_approve");
        } else if (saveResume(attempt)) {
          window.location.assign(
            freshSignInUrl(webBase, { resumeKey: attempt.key }),
          );
        } else {
          showNotRecorded(changeId, "confirming");
        }
        return;
      case "other_account":
        updateCard(changeId, () => initialCardState);
        setSignInNotice("other_account");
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
              t("web.requests.stepUp.approveUnavailable", {
                brand: t("brand"),
              }),
            retryAtLabel: outcome.retryAtLabel,
          },
        }));
        return;
      case "changed":
        applyReread(outcome.page, changeId, outcome.detail);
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
            t("web.requests.stepUp.declineUnavailable", { brand: t("brand") }),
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
            t("web.requests.stepUp.declineUnavailable", { brand: t("brand") }),
        }));
        return;
      case "changed":
        applyReread(outcome.page, change.id, outcome.detail);
        return;
      case "done":
        applyReread(outcome.page, change.id);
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
    const key = new URL(window.location.href).searchParams.get("resume");
    if (key === null) {
      const open = new Set(
        model.changes
          .filter((item) => item.kind === "open")
          .map((item) => item.id),
      );
      const left = takeRuleStepUpResumes(model.token);
      if (left.some((entry) => open.has(entry.proposal))) {
        setSignInNotice("unfinished");
      }
    } else {
      const entry = readRuleStepUpResume(key);
      if (entry?.token !== model.token) {
        stripResumeParam();
        setSignInNotice("too_long");
      } else if (entry.viewerId !== viewerId) {
        takeRuleStepUpResumes(model.token);
        stripResumeParam();
        setSignInNotice("other_account");
      } else {
        updateCard(entry.proposal, () => ({
          ...initialCardState,
          mode: "confirming",
          pending: true,
        }));
        void sendApproval(entry, { resumed: true });
      }
    }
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
        onOpenConfirm={(changeId) => {
          updateCard(changeId, () => ({
            ...initialCardState,
            mode: "confirming",
          }));
        }}
        onCloseConfirm={(changeId) => {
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
  const [otherAccount, setOtherAccount] = useState(false);
  const readHeld = useEffectEvent(() => {
    const held = takeRuleStepUpResumes(token);
    if (held.some((entry) => entry.viewerId !== viewerId)) {
      setOtherAccount(true);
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
        otherAccount ? t("web.requests.stepUp.signInOtherAccount") : undefined
      }
    />
  );
}
