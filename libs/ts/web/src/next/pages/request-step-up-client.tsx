"use client";

import { useTranslations } from "#translator";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import { renewStillOnce } from "./use-preview-renewals";

import {
  newIdempotencyKey,
  type ActionResult,
} from "../../shell/action-result";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { OpenedSignal, Opening } from "../../shell/opening";
import { announceSignOut, signOutTarget } from "../../shell/sign-out-signal";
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
  isGoalStepUp,
  stepUpCardId,
  type RuleStepUpCardState,
  type RequestStepUpModel,
  type RuleStepUpOpenChange,
  type RuleStepUpRefusal,
  type RuleStepUpSignInNotice,
} from "../../views/spaces/requests/step-up/rule-step-up-model";
import type { GoalEdits, StepUpEditReview } from "../../api/decision-review";
import {
  GoalStepUpDecisionView,
  type GoalStepUpReviewResult,
} from "../../views/spaces/requests/step-up/goal-step-up-decision-view";
import { ApprovalStepUpView } from "../../views/spaces/requests/step-up/approval-step-up-view";
import { GoalStepUpView } from "../../views/spaces/requests/step-up/goal-step-up-view";
import {
  claimedChecks,
  goalConfirmationKey,
} from "../../views/spaces/requests/step-up/model";
import { RuleStepUpView } from "../../views/spaces/requests/step-up/rule-step-up-view";
import {
  approveApprovalAction,
  approveGoalChangeAction,
  confirmGoalAction,
  declineApprovalAction,
  declineGoalChangeAction,
  notYetGoalAction,
  approveRuleAction,
  declineRuleAction,
  rereadRuleStepUpAction,
  reviewGoalEditsAction,
  type RuleStepUpActionOutcome,
} from "../actions/request-step-up";
import { networkResult } from "./network-result";
import { useDecisionOutcomes } from "./request-held";
import {
  attemptCard,
  attemptShown,
  inspectRuleStepUpResume,
  matchesRuleStepUpScope,
  stepUpScopeId,
  takeRuleStepUpResumes,
  type RuleStepUpResumeEntry,
  type RuleStepUpScope,
} from "./step-up-resume";
import { basedRouteHref } from "../../shell/route-navigation";
import { nextWaitingRequest } from "../actions/request";
import { usePhone } from "./use-phone";

function scopeOf(model: RequestStepUpModel): RuleStepUpScope {
  return {
    token: model.token,
    namespaceId: model.namespaceId,
    ...(model.spaceId ? { spaceId: model.spaceId } : {}),
    ...(model.kind === "goal" && model.requestId === undefined
      ? { goalId: model.goal }
      : { requestId: model.requestId }),
  };
}

export function RequestStepUpClient({
  initial,
  webBase,
  viewerId,
  normalHref,
}: {
  initial: RequestStepUpModel;
  webBase: string;
  viewerId: string;
  normalHref?: string;
}) {
  const t = useTranslations();
  const phone = usePhone();
  const [model, setModel] = useState<RequestStepUpModel>(initial);
  const [passes, setPasses] = useState<ReadonlySet<string>>(new Set());
  const [ready, setReady] = useState(!normalHref);
  const [notFound, setNotFound] = useState(false);
  const [offline, setOffline] = useState(false);
  const [nextRequestHref, setNextRequestHref] = useState<{
    forRequest: string;
    href: string;
  }>();
  const [refreshFailed, setRefreshFailed] = useState(false);
  const [cards, setCards] = useState<Record<string, RuleStepUpCardState>>({});
  const [signInNotice, setSignInNotice] = useState<RuleStepUpSignInNotice>();
  const [editsDiscarded, setEditsDiscarded] = useState(false);
  const abandonedEditRef = useRef<{ version: number; hash?: string } | null>(
    null,
  );
  const decisions = useDecisionOutcomes(model.namespaceId);
  const [decisionChange, setDecisionChange] = useState<string>();
  const cardId = stepUpCardId(model);
  const locked = decisions.locked(cardId);
  const modelRef = useRef<RequestStepUpModel>(initial);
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

  function reread() {
    const current = modelRef.current;
    const shown =
      current.kind === "rule" ? current.changes.map((c) => c.id) : [];
    void rereadRuleStepUpAction({
      token: current.token,
      shown,
      ...(current.kind === "goal" && current.goalLink
        ? { goalLink: true }
        : {}),
    })
      .then((reread) => {
        if (!reread.ok) return;
        if (!reread.value) {
          setNotFound(true);
          return;
        }
        if (reread.value.kind === "redirect") {
          window.location.assign(reread.value.href);
          return;
        }
        applyReread(reread.value);
      })
      .catch(() => {
        // Leave the page as it is; the server checks the hash when the person approves.
      });
  }
  const revalidate = useEffectEvent(reread);

  useEffect(() => {
    // Isolated browsers can open the page with navigator.onLine already false.
    const disconnected = () => {
      setOffline(true);
    };
    const connected = () => {
      setOffline(false);
    };
    const restored = (event: PageTransitionEvent) => {
      if (event.persisted) window.location.reload();
    };
    window.addEventListener("offline", disconnected);
    window.addEventListener("online", connected);
    window.addEventListener("pageshow", restored);
    window.addEventListener("lorebay:request-link-refresh", revalidate);
    return () => {
      window.removeEventListener("offline", disconnected);
      window.removeEventListener("online", connected);
      window.removeEventListener("pageshow", restored);
      window.removeEventListener("lorebay:request-link-refresh", revalidate);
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
    next: RequestStepUpModel,
    pressedId?: string,
    pressed?: {
      detail?: string;
      messageKey?: RuleStepUpRefusal["messageKey"];
    },
  ) {
    const previousById = new Map(
      modelRef.current.changes.map((item) => [item.id, item]),
    );
    const pressedRefusal =
      pressed?.detail || pressed?.messageKey
        ? {
            refusal: {
              code: "changed",
              detail: pressed.detail,
              messageKey: pressed.messageKey,
            },
          }
        : {};
    if (isGoalStepUp(next)) {
      const previous = modelRef.current;
      if (
        next.kind === "goal" &&
        next.requestId === undefined &&
        next.goalLink.receipt?.kind === "confirmed" &&
        previous.kind === "goal" &&
        previous.goal === next.goal
      ) {
        const confirmedPursuer =
          previous.goalLink?.confirmedPursuer ??
          (previous.asker.kind === "agent" ? previous.asker : undefined);
        next = { ...next, goalLink: { ...next.goalLink, confirmedPursuer } };
      }
      if (
        (next.kind === "goal-change" || next.kind === "goal-proposal") &&
        next.status === "pending" &&
        abandonedEditRef.current &&
        next.proposalVersion === abandonedEditRef.current.version &&
        next.hasCarriedEdit &&
        next.editHash === abandonedEditRef.current.hash &&
        next.baseReview
      ) {
        next = {
          ...next,
          review: next.baseReview,
          requiresStepUp: Boolean(next.baseRequiresStepUp),
          hasCarriedEdit: false,
          edit: undefined,
          editHash: undefined,
          editSource: next.baseEditSource ?? next.editSource,
          baseEditSource: undefined,
        };
      } else if (
        next.kind !== "goal-change" ||
        next.status !== "pending" ||
        next.proposalVersion !== abandonedEditRef.current?.version ||
        (next.hasCarriedEdit && next.editHash !== abandonedEditRef.current.hash)
      ) {
        abandonedEditRef.current = null;
        setEditsDiscarded(false);
      }
      if (
        next.kind === "goal" &&
        (modelRef.current.kind !== "goal" ||
          !next.preview ||
          !modelRef.current.preview ||
          goalConfirmationKey(next.preview) !==
            goalConfirmationKey(modelRef.current.preview))
      ) {
        setPasses(new Set());
      }
      updateCard(stepUpCardId(next), () => ({
        ...initialCardState,
        ...pressedRefusal,
      }));
    } else if (next.kind === "approval") {
      updateCard(next.requestId, () => ({
        ...initialCardState,
        ...pressedRefusal,
      }));
    }
    modelRef.current = next;
    setRefreshFailed(false);
    setModel(next);
    setCards((current) => {
      const updated: Record<string, RuleStepUpCardState> = { ...current };
      for (const item of next.changes) {
        if (item.id === pressedId) {
          updated[item.id] = {
            ...initialCardState,
            ...pressedRefusal,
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
        const card = current[item.id];
        if (revised || rightsChanged) {
          updated[item.id] = {
            ...initialCardState,
            ...(revised
              ? {
                  refusal: {
                    code: "changed",
                    fallbackKey: "web.requestStepUp.dialog.revisedNotice",
                  },
                }
              : {}),
          };
        } else if (next.hasReusableProof && card?.needsPassword) {
          updated[item.id] = {
            ...card,
            needsPassword: false,
            password: "",
          };
        }
      }
      return updated;
    });
  }

  const approveUnavailableKey =
    model.kind === "goal-change" || model.kind === "goal-proposal"
      ? "web.goalStepUp.decisionApproveUnavailable"
      : model.kind === "goal"
        ? "web.goalStepUp.approveUnavailable"
        : "web.requestStepUp.dialog.approveUnavailable";

  function showNotRecorded(changeId: string, mode: "idle" | "confirming") {
    updateCard(changeId, () => ({
      ...initialCardState,
      mode,
      refusal: {
        code: "not_recorded",
        fallbackKey: approveUnavailableKey,
      },
    }));
  }

  function handleApprove(change: RuleStepUpOpenChange) {
    const current = cards[change.id] ?? initialCardState;
    if (current.pending || offline || locked) return;
    const scope = scopeOf(modelRef.current);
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
        approveKey: newIdempotencyKey(),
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
    {
      password,
      resumed,
      askOnly,
    }: { password?: string; resumed?: boolean; askOnly?: boolean },
  ) {
    const changeId = attemptCard(attempt);
    setDecisionChange(changeId);
    const shown = new Set([
      ...attemptShown(attempt),
      ...modelRef.current.changes.map((item) => item.id),
      changeId,
    ]);
    const key =
      attempt.action === "confirmGoal"
        ? attempt.confirmKey
        : attempt.approveKey;
    const result = await decisions.run(
      stepUpScopeId(attempt),
      key,
      askOnly
        ? undefined
        : () =>
            attempt.action === "confirmGoal"
              ? confirmGoalAction({
                  token: attempt.token,
                  ...(attempt.goalId ? { goalLink: true } : {}),
                  viewerId: attempt.viewerId,
                  goal: attempt.goal,
                  revision: attempt.revision,
                  passes: [...attempt.passes],
                  stepUpKey: attempt.key,
                  confirmKey: attempt.confirmKey,
                  ...(password ? { password } : {}),
                  ...(resumed ? { resumed: true } : {}),
                })
              : attempt.action === "approveGoalChange"
                ? approveGoalChangeAction({
                    token: attempt.token,
                    viewerId: attempt.viewerId,
                    goal: attempt.goal,
                    version: attempt.version,
                    requiresStepUp: attempt.requiresStepUp,
                    ...(attempt.edit ? { edit: attempt.edit } : {}),
                    ...(attempt.editHash ? { editHash: attempt.editHash } : {}),
                    stepUpKey: attempt.key,
                    approveKey: attempt.approveKey,
                    ...(password ? { password } : {}),
                    ...(resumed ? { resumed: true } : {}),
                  })
                : attempt.action === "approveApproval"
                  ? approveApprovalAction({
                      token: attempt.token,
                      viewerId: attempt.viewerId,
                      version: attempt.version,
                      ...(attempt.preview !== undefined
                        ? { preview: attempt.preview }
                        : {}),
                      stepUpKey: attempt.key,
                      approveKey: attempt.approveKey,
                      ...(password ? { password } : {}),
                      ...(resumed ? { resumed: true } : {}),
                    })
                  : approveRuleAction({
                      token: attempt.token,
                      viewerId: attempt.viewerId,
                      proposal: attempt.proposal,
                      hash: attempt.hash,
                      stepUpKey: attempt.key,
                      approveKey: attempt.approveKey,
                      shown: [...shown],
                      ...(password ? { password } : {}),
                      ...(resumed ? { resumed: true } : {}),
                    }),
    );
    if (resumed) {
      dropResume(attempt.key);
      stripResumeParam();
    }
    if (!result || result === "accepted") {
      updateCard(changeId, (state) => ({
        ...state,
        pending: false,
        password: "",
      }));
      reread();
      return;
    }
    if (!result.ok || result.value.kind === "unknown_outcome") {
      updateCard(changeId, (state) => ({
        ...state,
        pending: false,
        password: "",
        refusal: result.ok
          ? { code: "unavailable", fallbackKey: approveUnavailableKey }
          : {
              code: result.code,
              messageKey: result.messageKey,
              detail: result.detail,
              fallbackKey: approveUnavailableKey,
            },
      }));
      reread();
      return;
    }

    const outcome = result.value;
    switch (outcome.kind) {
      case "sign_in": {
        // A sign-in that came back leaves again only after step-up passes and the decision itself asks.
        const allowSecondSignIn =
          resumed &&
          attempt.action === "approveApproval" &&
          attempt.stage === "step_up" &&
          outcome.stage === "decision";
        if (resumed && !allowSecondSignIn) {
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
          ...(attempt.action === "approveApproval"
            ? { stage: outcome.stage }
            : {}),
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
          ...(resumed &&
          attempt.action === "approveApproval" &&
          attempt.stage === "decision"
            ? { approveKey: attempt.approveKey }
            : {}),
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
            detail: outcome.detail,
            fallbackKey: approveUnavailableKey,
            retryAtLabel: outcome.retryAtLabel,
          },
        }));
        return;
      case "changed":
        applyReread(outcome.page, changeId, {
          detail: outcome.detail,
          messageKey: outcome.messageKey,
        });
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
            detail: outcome.detail,
            messageKey: outcome.messageKey,
            fallbackKey: "web.stepUp.refreshUnavailable",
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
    if (current.pending || offline || locked) return;
    setSignInNotice(undefined);
    setDecisionChange(change.id);
    updateCard(change.id, (state) => ({
      ...state,
      pending: true,
      refusal: undefined,
      declineError: undefined,
    }));

    const idempotencyKey = newIdempotencyKey();
    const result = await decisions.run(cardId, idempotencyKey, () =>
      declineRuleAction({
        token: model.token,
        proposal: change.id,
        hash: change.hash,
        idempotencyKey,
        shown: modelRef.current.changes.map((item) => item.id),
        dismiss,
        selectedId,
        text,
      }),
    );
    if (!result || result === "accepted") {
      updateCard(change.id, (state) => ({ ...state, pending: false }));
      reread();
      return;
    }
    finishDecline(change.id, result);
  }

  function finishDecline(
    changeId: string,
    result: ActionResult<RuleStepUpActionOutcome>,
  ) {
    if (!result.ok) {
      updateCard(changeId, (state) => ({
        ...state,
        pending: false,
        refusal: {
          code: result.code,
          messageKey: result.messageKey,
          detail: result.detail,
          fallbackKey: isGoalStepUp(model)
            ? "web.goalStepUp.declineUnavailable"
            : "web.requestStepUp.dialog.declineUnavailable",
        },
      }));
      return;
    }

    const outcome = result.value;
    switch (outcome.kind) {
      case "decline_refused":
        updateCard(changeId, (state) => ({
          ...state,
          mode: "declining",
          pending: false,
          declineError: {
            detail: outcome.detail,
            messageKey: outcome.messageKey,
            fallbackKey: isGoalStepUp(model)
              ? "web.goalStepUp.declineUnavailable"
              : "web.requestStepUp.dialog.declineUnavailable",
          },
        }));
        return;
      case "changed":
        applyReread(outcome.page, changeId, {
          detail: outcome.detail,
          messageKey: outcome.messageKey,
        });
        return;
      case "done":
        applyReread(outcome.page, changeId);
        return;
      case "refused_refresh_failed":
        updateCard(changeId, (state) => ({
          ...state,
          pending: true,
          refusal: {
            code: "refresh_failed",
            detail: outcome.detail,
            messageKey: outcome.messageKey,
            fallbackKey: "web.stepUp.refreshUnavailable",
          },
        }));
        return;
      case "redirect":
        window.location.assign(outcome.href);
        return;
      case "recorded_refresh_failed":
        setRefreshFailed(true);
        updateCard(changeId, () => initialCardState);
        return;
      case "not_found":
        setNotFound(true);
        return;
      default:
        updateCard(changeId, (state) => ({ ...state, pending: false }));
        return;
    }
  }

  function handleGoalConfirm() {
    if (model.kind !== "goal" || !model.preview) return;
    const card = cards[cardId] ?? initialCardState;
    if (card.pending || offline || locked) return;
    const scope = scopeOf(model);
    const resume = new URL(window.location.href).searchParams.get("resume");
    const held =
      model.goalLink && resume ? inspectRuleStepUpResume(resume) : undefined;
    const resumed =
      held?.kind === "valid" &&
      held.entry.action === "confirmGoal" &&
      !held.entry.sent &&
      held.entry.viewerId === viewerId &&
      matchesRuleStepUpScope(held.entry, scope) &&
      held.entry.revision === model.preview.revision
        ? held.entry
        : undefined;
    takeRuleStepUpResumes(scope);
    if (model.goalLink && resume && !resumed) stripResumeParam();
    setSignInNotice(undefined);
    updateCard(cardId, (state) => ({
      ...state,
      password: "",
      pending: true,
      refusal: undefined,
    }));
    const entry: RuleStepUpResumeEntry = {
      ...scope,
      action: "confirmGoal",
      goal: model.goal,
      revision: model.preview.revision,
      passes: claimedChecks(model.preview).filter((key) => passes.has(key)),
      key: resumed?.key ?? newIdempotencyKey(),
      confirmKey: resumed?.confirmKey ?? newIdempotencyKey(),
      viewerId,
      sent: Boolean(resumed),
      made: resumed?.made ?? Date.now(),
    };
    if (resumed) saveResume(entry);
    void sendApproval(entry, {
      password: card.needsPassword ? card.password : undefined,
      resumed: Boolean(resumed),
    });
  }
  async function handleGoalNotYet(reason: string) {
    if (model.kind !== "goal") return;
    const revision = model.goalRevision;
    if (revision === undefined) return;
    const current = cards[cardId] ?? initialCardState;
    if (current.pending || offline || locked) return;
    if (model.goalLink) {
      takeRuleStepUpResumes(scopeOf(model));
      stripResumeParam();
    }
    setSignInNotice(undefined);
    updateCard(cardId, (state) => ({
      ...state,
      pending: true,
      refusal: undefined,
      declineError: undefined,
    }));
    const idempotencyKey = newIdempotencyKey();
    const result = await decisions.run(cardId, idempotencyKey, () =>
      notYetGoalAction({
        token: model.token,
        ...(model.goalLink ? { goalLink: true } : {}),
        goal: model.goal,
        revision,
        reason,
        idempotencyKey,
      }),
    );
    if (!result || result === "accepted") {
      updateCard(cardId, (state) => ({ ...state, pending: false }));
      reread();
      return;
    }
    finishDecline(cardId, result);
  }

  function handleGoalDecisionApprove(override?: {
    edit?: GoalEdits;
    editHash?: string;
    requiresStepUp: boolean;
  }) {
    if (model.kind !== "goal-change" && model.kind !== "goal-proposal") return;
    const card = cards[model.requestId] ?? initialCardState;
    if (card.pending || offline || locked || !model.canApprove) return;
    const targetEdit = override ? override.edit : model.edit;
    const targetEditHash = override ? override.editHash : model.editHash;
    const targetRequiresStepUp = override
      ? override.requiresStepUp
      : model.requiresStepUp;
    const approveKey = newIdempotencyKey();
    takeRuleStepUpResumes(scopeOf(model));
    setSignInNotice(undefined);
    updateCard(model.requestId, (state) => ({
      ...state,
      password: "",
      pending: true,
      refusal: undefined,
    }));
    void sendApproval(
      {
        ...scopeOf(model),
        action: "approveGoalChange",
        goal: model.goal,
        version: model.proposalVersion,
        requiresStepUp: targetRequiresStepUp,
        ...(targetEdit ? { edit: targetEdit } : {}),
        ...(targetEditHash ? { editHash: targetEditHash } : {}),
        key: newIdempotencyKey(),
        approveKey,
        viewerId,
        sent: false,
        made: Date.now(),
      },
      { password: card.needsPassword ? card.password : undefined },
    );
  }

  async function handleReviewGoalEdits(
    edit: GoalEdits,
  ): Promise<GoalStepUpReviewResult> {
    if (model.kind !== "goal-change" && model.kind !== "goal-proposal") {
      return { kind: "handled" };
    }
    const result = await networkResult(() =>
      reviewGoalEditsAction({
        token: model.token,
        goal: model.goal,
        version: model.proposalVersion,
        edit,
      }),
    );
    if (!result.ok) {
      return {
        kind: "invalid",
        detail: result.detail || t("web.goalStepUp.editPreviewFailed"),
      };
    }
    const outcome = result.value;
    switch (outcome.kind) {
      case "ok":
        return { kind: "ok", review: outcome.review };
      case "invalid":
        return { kind: "invalid", detail: outcome.detail };
      case "changed":
        applyReread(outcome.page, model.requestId, {
          detail: outcome.detail,
          messageKey: outcome.messageKey,
        });
        return { kind: "handled" };
      case "refused_refresh_failed":
        updateCard(model.requestId, (state) => ({
          ...state,
          pending: true,
          password: "",
          refusal: {
            code: "refresh_failed",
            detail: outcome.detail,
            messageKey: outcome.messageKey,
            fallbackKey: "web.stepUp.refreshUnavailable",
          },
        }));
        return { kind: "handled" };
      case "redirect":
        window.location.assign(outcome.href);
        return { kind: "handled" };
      case "not_found":
        setNotFound(true);
        return { kind: "handled" };
    }
  }

  function handleAbandonCarriedEdit() {
    if (model.kind !== "goal-change" && model.kind !== "goal-proposal") return;
    if (!model.baseReview) return;
    abandonedEditRef.current = {
      version: model.proposalVersion,
      hash: model.editHash,
    };
    takeRuleStepUpResumes(scopeOf(model));
    stripResumeParam();
    const next: RequestStepUpModel = {
      ...model,
      review: model.baseReview,
      requiresStepUp: Boolean(model.baseRequiresStepUp),
      hasCarriedEdit: false,
      edit: undefined,
      editHash: undefined,
      editSource: model.baseEditSource ?? model.editSource,
      baseEditSource: undefined,
    };
    modelRef.current = next;
    setModel(next);
    setEditsDiscarded(true);
    updateCard(model.requestId, () => initialCardState);
  }

  async function handleGoalDecisionDecline(reason?: string) {
    if (model.kind !== "goal-change" && model.kind !== "goal-proposal") return;
    const current = cards[model.requestId] ?? initialCardState;
    if (current.pending || offline || locked || !model.canDecline) return;
    setSignInNotice(undefined);
    updateCard(model.requestId, (state) => ({
      ...state,
      pending: true,
      refusal: undefined,
      declineError: undefined,
    }));
    const idempotencyKey = newIdempotencyKey();
    const result = await decisions.run(model.requestId, idempotencyKey, () =>
      declineGoalChangeAction({
        token: model.token,
        goal: model.goal,
        version: model.proposalVersion,
        ...(reason ? { reason } : {}),
        idempotencyKey,
      }),
    );
    if (!result || result === "accepted") {
      updateCard(model.requestId, (state) => ({ ...state, pending: false }));
      reread();
      return;
    }
    finishDecline(model.requestId, result);
  }

  function handleApprovalApprove() {
    if (model.kind !== "approval") return;
    const card = cards[model.requestId] ?? initialCardState;
    if (
      card.pending ||
      offline ||
      locked ||
      !model.canApprove ||
      model.approveVersion === undefined
    )
      return;
    const approveKey = card.approveKey ?? newIdempotencyKey();
    takeRuleStepUpResumes(scopeOf(model));
    setSignInNotice(undefined);
    updateCard(model.requestId, (state) => ({
      ...state,
      password: "",
      pending: true,
      refusal: undefined,
    }));
    void sendApproval(
      {
        ...scopeOf(model),
        action: "approveApproval",
        version: model.approveVersion,
        ...(model.approvePreview !== undefined
          ? { preview: model.approvePreview }
          : {}),
        key: newIdempotencyKey(),
        approveKey,
        viewerId,
        sent: false,
        made: Date.now(),
      },
      { password: card.needsPassword ? card.password : undefined },
    );
  }

  async function handleApprovalDecline(reason?: string) {
    if (model.kind !== "approval") return;
    const current = cards[model.requestId] ?? initialCardState;
    if (
      current.pending ||
      offline ||
      locked ||
      !model.canDecline ||
      model.declineVersion === undefined
    )
      return;
    const version = model.declineVersion;
    setSignInNotice(undefined);
    updateCard(model.requestId, (state) => ({
      ...state,
      pending: true,
      refusal: undefined,
      declineError: undefined,
    }));
    const idempotencyKey = newIdempotencyKey();
    const result = await decisions.run(model.requestId, idempotencyKey, () =>
      declineApprovalAction({
        token: model.token,
        version,
        ...(reason ? { reason } : {}),
        idempotencyKey,
      }),
    );
    if (!result || result === "accepted") {
      updateCard(model.requestId, (state) => ({ ...state, pending: false }));
      reread();
      return;
    }
    finishDecline(model.requestId, result);
  }

  const runResume = useEffectEvent(() => {
    const scope = scopeOf(model);
    const params = new URL(window.location.href).searchParams;
    const openGoalStepUp =
      model.status === "pending" &&
      (model.kind === "goal" ||
        ((model.kind === "goal-change" ||
          model.kind === "goal-proposal" ||
          model.kind === "approval") &&
          !model.readOnly));
    const isOpenStepUp =
      model.status === "pending" &&
      (openGoalStepUp || model.changes.some((item) => item.kind === "open"));
    const open = new Set(
      model.changes
        .filter((item) => item.kind === "open")
        .map((item) => item.id),
    );
    if (openGoalStepUp) open.add(cardId);
    const decided = new Set(
      model.changes
        .filter((item) => item.kind === "decided")
        .map((item) => item.id),
    );
    if (
      (isGoalStepUp(model) || model.kind === "approval") &&
      model.status !== "pending"
    )
      decided.add(cardId);
    const key = params.get("resume");
    if (key === null) {
      const left = takeRuleStepUpResumes(scope).filter(
        (entry) => entry.viewerId === viewerId,
      );
      const sent = left.find((entry) => entry.sent);
      if (sent && Date.now() - sent.made < resumeMaxAgeMs) {
        saveResume(sent);
        void sendApproval(sent, { resumed: true, askOnly: true });
      } else if (sent) {
        setSignInNotice("check_request_expired");
      } else if (left.some((entry) => open.has(attemptCard(entry)))) {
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
        if (!decided.has(attemptCard(entry))) {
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
      } else if (entry.goalId && !entry.sent) {
        if (
          model.kind === "goal" &&
          entry.action === "confirmGoal" &&
          model.preview?.revision === entry.revision
        ) {
          setPasses(new Set(entry.passes));
          updateCard(cardId, () => ({
            ...initialCardState,
            mode: "confirming",
          }));
        } else {
          dropResume(entry.key);
          stripResumeParam();
          if (model.status === "pending")
            updateCard(cardId, () => ({
              ...initialCardState,
              refusal: {
                code: "changed",
                messageKey: "web.goalStepUp.goalChanged",
              },
            }));
        }
      } else {
        // Persist `sent` before dispatch so any reload treats the outcome as unknown.
        const sentEntry: RuleStepUpResumeEntry = { ...entry, sent: true };
        saveResume(sentEntry);
        if (
          entry.action === "confirmGoal" &&
          model.kind === "goal" &&
          model.preview?.revision === entry.revision
        )
          setPasses(new Set(entry.passes));
        updateCard(attemptCard(entry), () => ({
          ...initialCardState,
          mode: "confirming",
          pending: true,
        }));
        void sendApproval(sentEntry, { resumed: true, askOnly: entry.sent });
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

  const approvalNextFrom =
    model.kind === "approval" && model.status !== "pending" && model.inboxHref
      ? model.requestId
      : undefined;
  const approvalNamespace = model.namespaceId;
  useEffect(() => {
    if (!approvalNextFrom) return;
    let active = true;
    void nextWaitingRequest(approvalNamespace, approvalNextFrom).then(
      (next) => {
        if (!active || !next) return;
        const inbox = basedRouteHref(webBase, "inbox");
        if (!inbox) return;
        const params = new URLSearchParams({
          namespace: approvalNamespace,
          request: next.id,
        });
        setNextRequestHref({
          forRequest: approvalNextFrom,
          href: `${inbox}?${params.toString()}`,
        });
      },
      () => {
        if (active) setNextRequestHref(undefined);
      },
    );
    return () => {
      active = false;
    };
  }, [approvalNamespace, approvalNextFrom, webBase]);

  if (notFound) {
    return <AddressStateView state="unknown" outside="decision" />;
  }

  if (!ready) {
    if (model.kind === "approval") {
      return (
        <ApprovalStepUpView
          model={model}
          phone={phone}
          online={!offline}
          loading
          navigation={navigation}
          card={initialCardState}
          onApprove={() => {}}
          onDecline={() => {}}
          onMode={() => {}}
          onPassword={() => {}}
          onClearError={() => {}}
        />
      );
    }
    return null;
  }

  return (
    <>
      {model.requestId && (
        <>
          {model.spaceId && (
            <Opening
              namespace={model.namespaceId}
              space={model.spaceId}
              object={{ kind: "request", id: model.requestId }}
              base={webBase}
              released={released}
            />
          )}
          {model.waitsOnReader && (
            <OpenedSignal
              namespace={model.namespaceId}
              request={model.requestId}
              base={webBase}
              released={released}
            />
          )}
        </>
      )}
      {model.kind === "approval" ? (
        <ApprovalStepUpView
          model={model}
          phone={phone}
          online={!offline}
          refreshFailed={refreshFailed}
          signInNotice={signInNotice}
          decisionStatus={decisions.outcome(model.requestId)}
          nextRequestHref={
            nextRequestHref?.forRequest === model.requestId
              ? nextRequestHref.href
              : undefined
          }
          navigation={navigation}
          card={{
            ...(cards[model.requestId] ?? initialCardState),
            pending: locked || Boolean(cards[model.requestId]?.pending),
          }}
          onApprove={handleApprovalApprove}
          onDecline={(reason) => {
            void handleApprovalDecline(reason);
          }}
          onMode={(mode) => {
            if (mode === "idle") {
              takeRuleStepUpResumes(scopeOf(model));
              stripResumeParam();
            }
            updateCard(model.requestId, () => ({ ...initialCardState, mode }));
          }}
          onPassword={(password) => {
            updateCard(model.requestId, (state) => ({ ...state, password }));
          }}
          onClearError={() => {
            updateCard(model.requestId, (state) => ({
              ...state,
              declineError: undefined,
            }));
          }}
          onRetryOnline={() => {
            setOffline(!navigator.onLine);
          }}
          onReload={() => {
            window.location.reload();
          }}
        />
      ) : model.kind !== "rule" && model.kind !== "goal" ? (
        <GoalStepUpDecisionView
          model={model}
          phone={phone}
          online={!offline}
          refreshFailed={refreshFailed}
          signInNotice={signInNotice}
          editsDiscarded={editsDiscarded}
          decisionStatus={decisions.outcome(model.requestId)}
          navigation={navigation}
          card={{
            ...(cards[model.requestId] ?? initialCardState),
            pending: locked || Boolean(cards[model.requestId]?.pending),
          }}
          onApprove={() => {
            handleGoalDecisionApprove();
          }}
          onEditApprove={(
            edit: GoalEdits | undefined,
            review: StepUpEditReview,
          ) => {
            handleGoalDecisionApprove({
              edit,
              editHash: review.edit_hash ?? undefined,
              requiresStepUp: review.requires_step_up,
            });
          }}
          onReviewEdits={handleReviewGoalEdits}
          onAbandonCarriedEdit={handleAbandonCarriedEdit}
          onEnterEditMode={() => {
            updateCard(model.requestId, () => initialCardState);
          }}
          onExitEditMode={() => {
            updateCard(model.requestId, () => initialCardState);
          }}
          onDecline={(reason) => {
            void handleGoalDecisionDecline(reason);
          }}
          onMode={(mode) => {
            if (mode === "idle") {
              takeRuleStepUpResumes(scopeOf(model));
              stripResumeParam();
            }
            updateCard(model.requestId, () => ({ ...initialCardState, mode }));
          }}
          onPassword={(password) => {
            updateCard(model.requestId, (state) => ({ ...state, password }));
          }}
          onClearError={() => {
            updateCard(model.requestId, (state) => ({
              ...state,
              declineError: undefined,
            }));
          }}
          onRetryOnline={() => {
            setOffline(!navigator.onLine);
          }}
          onReload={() => {
            window.location.reload();
          }}
        />
      ) : model.kind === "goal" ? (
        <GoalStepUpView
          model={model}
          webBase={webBase}
          phone={phone}
          online={!offline}
          refreshFailed={refreshFailed}
          signInNotice={signInNotice}
          decisionStatus={decisions.outcome(cardId)}
          navigation={navigation}
          onRenewEvidence={(token, signal) =>
            renewStillOnce(webBase, model.namespaceId, token, signal)
          }
          card={{
            ...(cards[cardId] ?? initialCardState),
            pending: locked || Boolean(cards[cardId]?.pending),
          }}
          passes={passes}
          onPasses={(key, checked) => {
            setPasses((current) => {
              const next = new Set(current);
              if (checked) next.add(key);
              else next.delete(key);
              return next;
            });
          }}
          onConfirm={handleGoalConfirm}
          onNotYet={(reason) => {
            void handleGoalNotYet(reason);
          }}
          onMode={(mode) => {
            if (mode === "idle" && !model.goalLink) {
              takeRuleStepUpResumes(scopeOf(model));
              stripResumeParam();
            }
            updateCard(cardId, () => ({ ...initialCardState, mode }));
          }}
          onPassword={(password) => {
            updateCard(cardId, (state) => ({ ...state, password }));
          }}
          onClearError={() => {
            updateCard(cardId, (state) => ({
              ...state,
              declineError: undefined,
            }));
          }}
          onRetryOnline={() => {
            setOffline(!navigator.onLine);
          }}
          onReload={() => {
            window.location.reload();
          }}
        />
      ) : (
        <RuleStepUpView
          model={model}
          webBase={webBase}
          phone={phone}
          online={!offline}
          refreshFailed={refreshFailed}
          signInNotice={signInNotice}
          decisionStatus={decisions.outcome(model.requestId)}
          decisionChange={decisionChange}
          cards={
            locked
              ? Object.fromEntries(
                  model.changes.map(({ id }) => [
                    id,
                    { ...(cards[id] ?? initialCardState), pending: true },
                  ]),
                )
              : cards
          }
          navigation={navigation}
          onRetryOnline={() => {
            setOffline(!navigator.onLine);
          }}
          onReload={() => {
            window.location.reload();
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
      )}
    </>
  );
}

/** A held approval that came back to an account which can't open the request. */
export function RequestStepUpLost({
  token,
  targetKind = "rule",
  viewerId,
  viewerEmail: initialEmail,
  changeAccountHref,
  homeHref,
  startHref,
  webBase,
}: {
  token: string;
  targetKind?: "rule" | "goal";
  viewerId: string;
  viewerEmail?: string;
  changeAccountHref?: string;
  homeHref?: string;
  startHref?: string;
  webBase?: string;
}) {
  const t = useTranslations();
  const [kind, setKind] = useState<
    "rule" | "goal" | "goal-decision" | "approval"
  >(targetKind);
  const [note, setNote] = useState<"other_account" | "other_account_sent">();
  const [viewerEmail, setViewerEmail] = useState<string | undefined>(
    initialEmail,
  );
  const [signOutFailed, setSignOutFailed] = useState(false);
  const readHeld = useEffectEvent(() => {
    const key = new URL(window.location.href).searchParams.get("resume");
    if (key === null) return;
    const inspected = inspectRuleStepUpResume(key);
    if (
      inspected.kind === "missing" ||
      inspected.entry.token !== token ||
      (targetKind === "goal" && !inspected.entry.goalId)
    ) {
      return;
    }
    setKind(
      inspected.entry.action === "approveGoalChange"
        ? "goal-decision"
        : inspected.entry.action === "confirmGoal"
          ? "goal"
          : inspected.entry.action === "approveApproval"
            ? "approval"
            : "rule",
    );
    if (inspected.kind === "valid") dropResume(key);
    stripResumeParam();
    if (inspected.entry.viewerId !== viewerId) {
      setNote(inspected.entry.sent ? "other_account_sent" : "other_account");
      if (!initialEmail && webBase) {
        const base = webBase.replace(/\/+$/u, "");
        void fetch(`${base}/web/me-tab?email=1`)
          .then(async (response) => {
            if (response.status !== 200) return;
            const data = (await response.json()) as { email?: string };
            if (typeof data.email === "string" && data.email)
              setViewerEmail(data.email);
          })
          .catch(() => undefined);
      }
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

  const noteText =
    note === "other_account"
      ? t("web.stepUp.signInOtherAccount")
      : note === "other_account_sent"
        ? targetKind === "goal"
          ? t("web.goalStepUp.linkOtherAccountSent")
          : t(
              kind === "goal-decision"
                ? "web.goalStepUp.decisionSignInOtherAccountSent"
                : kind === "goal"
                  ? "web.goalStepUp.signInOtherAccountSent"
                  : "web.requestStepUp.dialog.signInOtherAccountSent",
              { kind },
            )
        : undefined;

  if (note && viewerEmail) {
    return (
      <AddressStateView
        state="other-account"
        outside="decision"
        email={viewerEmail}
        note={note === "other_account_sent" ? noteText : undefined}
        changeAccountFailed={signOutFailed}
        onChangeAccount={
          webBase && changeAccountHref
            ? () => {
                setSignOutFailed(false);
                const { base, basePath } = signOutTarget(webBase);
                void fetch(base + "/web/sign-out", {
                  method: "POST",
                  headers: { "X-Lorebay-Request": "1" },
                })
                  .then((response) => {
                    if (response.status !== 204) {
                      setSignOutFailed(true);
                      return;
                    }
                    announceSignOut(basePath);
                    window.location.replace(changeAccountHref);
                  })
                  .catch(() => {
                    setSignOutFailed(true);
                  });
              }
            : undefined
        }
        changeAccountHref={!webBase ? changeAccountHref : undefined}
        homeHref={homeHref}
      />
    );
  }

  return (
    <AddressStateView
      state="unknown"
      outside="decision"
      note={noteText}
      backHref={homeHref ?? startHref}
      backIsHome={Boolean(homeHref)}
    />
  );
}
