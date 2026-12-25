"use client";

import { useTranslations } from "#translator";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useEffect, useMemo, useRef, useState } from "react";

import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { OpenedSignal, Opening } from "../../shell/opening";
import {
  initialCardState,
  type RuleStepUpCardState,
  type RuleStepUpModel,
  type RuleStepUpOpenChange,
} from "../../views/spaces/requests/step-up/rule-step-up-model";
import { RuleStepUpView } from "../../views/spaces/requests/step-up/rule-step-up-view";
import {
  approveRuleAction,
  declineRuleAction,
} from "../actions/request-step-up";
import { networkResult } from "./network-result";
import { usePhone } from "./use-phone";

export function RequestStepUpClient({
  initial,
  webBase,
}: {
  initial: RuleStepUpModel;
  webBase: string;
}) {
  const t = useTranslations();
  const phone = usePhone();
  const [model, setModel] = useState<RuleStepUpModel>(initial);
  const [notFound, setNotFound] = useState(false);
  const [offline, setOffline] = useState(false);
  const [refreshFailed, setRefreshFailed] = useState(false);
  const [cards, setCards] = useState<Record<string, RuleStepUpCardState>>({});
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

  async function handleApprove(change: RuleStepUpOpenChange) {
    const current = cards[change.id] ?? initialCardState;
    if (current.pending || offline) return;
    const password = current.needsPassword ? current.password : undefined;
    updateCard(change.id, (state) => ({
      ...state,
      password: "",
      pending: true,
      refusal: undefined,
    }));

    const result = await networkResult(() =>
      approveRuleAction({
        token: model.token,
        proposal: change.id,
        hash: change.hash,
        stepUpKey: newIdempotencyKey(),
        approveKey: approveKeyFor(change),
        shown: modelRef.current.changes.map((item) => item.id),
        ...(password ? { password } : {}),
      }),
    );

    if (!result.ok) {
      updateCard(change.id, (state) => ({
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
      case "password":
        updateCard(change.id, (state) => ({
          ...state,
          mode: "confirming",
          needsPassword: true,
          password: "",
          pending: false,
          refusal: undefined,
        }));
        return;
      case "refused":
        updateCard(change.id, (state) => ({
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
      case "decline_refused":
        updateCard(change.id, (state) => ({ ...state, pending: false }));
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
        onApprove={(change) => {
          void handleApprove(change);
        }}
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
