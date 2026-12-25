"use client";

import { useTranslations } from "#translator";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useEffect, useMemo, useRef, useState } from "react";

import type { KnowledgeReview } from "../../api/decision-review";
import { newIdempotencyKey } from "../../shell/action-result";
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

type PreservedProposal = KnowledgeReview & {
  complete: boolean;
  previousBody?: string;
};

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
  const [cards, setCards] = useState<Record<string, RuleStepUpCardState>>({});
  const approveKeys = useRef(new Map<string, string>());
  const [preserved, setPreserved] = useState<Record<string, PreservedProposal>>(
    () =>
      Object.fromEntries(
        initial.changes.flatMap((change) =>
          change.kind === "open" ? [[change.id, change.proposal]] : [],
        ),
      ),
  );
  const released = useMemo(() => new Set(model.released), [model.released]);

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

  function rememberProposals(next: RuleStepUpModel) {
    const updates: Record<string, PreservedProposal> = {};
    for (const change of next.changes) {
      if (change.kind === "open") {
        updates[change.id] = change.proposal;
      }
    }
    if (Object.keys(updates).length > 0) {
      setPreserved((current) => ({ ...current, ...updates }));
    }
  }

  function updateCard(
    changeId: string,
    patch: (current: RuleStepUpCardState) => RuleStepUpCardState,
  ) {
    setCards((current) => ({
      ...current,
      [changeId]: patch(current[changeId] ?? initialCardState),
    }));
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
    // Clear the password field immediately on every submit.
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
          detail: result.detail ?? t("web.requests.stepUp.approveUnavailable"),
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
              outcome.detail ?? t("web.requests.stepUp.approveUnavailable"),
            retryAt: outcome.retryAt,
            retryAtLabel: outcome.retryAtLabel,
          },
        }));
        return;
      case "changed":
        rememberProposals(outcome.page);
        setModel(outcome.page);
        updateCard(change.id, () => ({
          ...initialCardState,
          ...(outcome.detail
            ? {
                refusal: {
                  code: "changed",
                  detail: outcome.detail,
                },
              }
            : {}),
        }));
        return;
      case "done":
        rememberProposals(outcome.page);
        setModel(outcome.page);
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
          detail: result.detail ?? t("web.requests.stepUp.declineUnavailable"),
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
            outcome.detail ?? t("web.requests.stepUp.declineUnavailable"),
        }));
        return;
      case "changed":
        rememberProposals(outcome.page);
        setModel(outcome.page);
        updateCard(change.id, () => ({
          ...initialCardState,
          ...(outcome.detail
            ? {
                refusal: {
                  code: "changed",
                  detail: outcome.detail,
                },
              }
            : {}),
        }));
        return;
      case "done":
        rememberProposals(outcome.page);
        setModel(outcome.page);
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
        namespace={model.namespaceSlug}
        space={model.spaceSlug}
        object={{ kind: "request", id: model.requestId }}
        base={webBase}
        released={released}
      />
      {model.waitsOnReader && (
        <OpenedSignal
          namespace={model.namespaceSlug}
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
        cards={cards}
        preserved={preserved}
        navigation={{ released, namespace: model.namespaceSlug }}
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
