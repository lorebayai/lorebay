"use client";

import type { WritesClosed } from "../../api/space-settings";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { usePathname, useRouter } from "next/navigation";
import {
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useTransition,
} from "react";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import { OpenedSignal, Opening } from "../../shell/opening";
import type { RouteNavigation } from "../../shell/route-navigation";
import { unnamedComputer } from "../../views/account/accounts/sign-in/unnamed-computer";
import { notMeRequestAction } from "../actions/request";
import type {
  DecisionDetails,
  Outcome,
  Request,
} from "../../views/spaces/requests/request";
import {
  FailedRequestDrawer,
  FocusedRequestRecovery,
  FocusedRequestView,
} from "../../views/spaces/requests/focused-request/focused-request-view";
import type { KnowledgeReviewActions } from "../../views/spaces/requests/waiting-on-you/review-evidence";
import type { DecisionReview } from "../../api/decision-review";
import { mergeKnowledgeEntries } from "./inbox-projection";
import { HoldMove } from "../layouts/moved-address";
import { networkResult } from "./network-result";
import {
  clearMemoryDraft,
  readMemoryDrafts,
  writeMemoryDraft,
  type MemoryDraftOwner,
} from "./unsent-draft-memory";

function draftOwnerOf(
  viewer: string,
  variant: "page" | "drawer",
  model: FocusedRequestModel,
): MemoryDraftOwner {
  return {
    viewer,
    namespaceId: model.writeTarget.namespace,
    slot: variant === "page" ? "request-page" : "request-drawer",
    spaceId: model.writeTarget.space,
  };
}
import {
  clientHold,
  clientNotMeHold,
  decisionIntent,
  holdDelay,
  holdFromResult,
  holdOutcome,
  refreshErrorCodes,
  requestUnavailable,
  sendDecision,
  undoIntent,
  type ClientHold,
  type WriteIntent,
} from "./request-decision";
import type { FocusedRequestModel } from "./request-projection";
import { usePhone } from "./use-phone";

// TODO(#1778): drop once request.already_decided carries channel_code and channel_values.
function normalizeAlreadyDecidedText(detail: string): string {
  return detail
    .replaceAll(` CLI, ${unnamedComputer} `, " via CLI ")
    .replaceAll(" CLI, Lorebay CLI ", " via CLI ")
    .replace(
      / CLI, ([^:]+?) at (\d{1,2}:\d{2} [AP]M):/u,
      " via CLI ($1) at $2:",
    )
    .replace(/ CLI at (\d{1,2}:\d{2} [AP]M):/u, " via CLI at $1:");
}

type ClientError = {
  messageKey?: Parameters<Translate>[0];
  detail?: string;
  fallback: "decision" | "notMe";
};

function showClientError(
  t: Translate,
  entry: ClientError | undefined,
): string | undefined {
  if (!entry) return undefined;
  return (
    refusalText(t, entry) ??
    (entry.fallback === "notMe"
      ? t("web.requests.notMe.unavailable", { brand: t("brand") })
      : requestUnavailable(t))
  );
}

type OptimisticOutcome = {
  verb: string;
  answer: string;
  reason?: string;
};

type FailedWrite = {
  requestId: string;
  intent: WriteIntent;
  idempotencyKey: string;
  error: ClientError;
};

function sameWriteIntent(
  left: WriteIntent | undefined,
  right: WriteIntent,
): boolean {
  if (!left || left.kind !== right.kind) return false;
  switch (right.kind) {
    case "approve_knowledge":
      return (
        left.kind === "approve_knowledge" &&
        left.proposal === right.proposal &&
        left.hash === right.hash
      );
    case "decline_knowledge":
      return (
        left.kind === "decline_knowledge" &&
        left.proposal === right.proposal &&
        left.hash === right.hash &&
        left.selectedId === right.selectedId &&
        left.text === right.text
      );
    case "undo":
    case "approve":
      return left.kind === right.kind && left.version === right.version;
    case "option":
      return (
        left.kind === "option" &&
        left.version === right.version &&
        left.optionId === right.optionId
      );
    case "text":
      return (
        left.kind === "text" &&
        left.version === right.version &&
        left.text === right.text
      );
    case "decline":
      return (
        left.kind === "decline" &&
        left.version === right.version &&
        left.reason === right.reason
      );
  }
}

type KnowledgeProposal = Extract<
  DecisionReview,
  { kind: "knowledge" }
>["proposals"][number];
type KnowledgeEntries = Extract<
  DecisionReview,
  { kind: "knowledge" }
>["entries"];
type SettledProposal = KnowledgeProposal & {
  state: "approved" | "declined";
  entries?: KnowledgeEntries;
};

function withSettledProposals(
  request: Request,
  status: FocusedRequestModel["status"],
  settled: Readonly<Record<string, SettledProposal>>,
): Request {
  if (request.reviewError) return request;
  const review = request.review;
  if (review && review.kind !== "knowledge") return request;
  const live = review?.kind === "knowledge" ? review.proposals : [];
  if (!live.length && status !== "pending") return request;
  const proposals = live.map((proposal) => {
    const done = settled[proposal.id];
    return done && done.change.hash === proposal.change.hash ? done : proposal;
  });
  for (const done of Object.values(settled))
    if (!live.some(({ id }) => id === done.id)) proposals.push(done);
  if (!proposals.length) return request;
  const entries = mergeKnowledgeEntries(
    review?.entries,
    Object.values(settled),
  );
  return {
    ...request,
    review: {
      kind: "knowledge",
      proposals,
      ...(entries ? { entries } : {}),
    },
  };
}

export function FocusedRequestClient({
  variant,
  model,
  failure,
  viewer,
  closed,
  navigation,
  phone: phoneOverride,
  back,
  onClose,
  finalFocus,
}: {
  variant: "page" | "drawer";
  model: FocusedRequestModel | undefined;
  /** The request couldn't be read, so the drawer offers to read it again. */
  failure?: { detail?: string };
  viewer?: string;
  closed?: WritesClosed;
  navigation: RouteNavigation;
  phone?: boolean;
  back?: { href: string; label: string };
  onClose?: () => void;
  finalFocus?: string;
}) {
  const t = useTranslations();
  const router = useRouter();
  const refresh = useAppRefresh();
  const pathname = usePathname();
  const onNavigate = useAppNavigate();
  const mediaPhone = usePhone();
  const phone = phoneOverride ?? mediaPhone;

  const [tracked, setTracked] = useState(model);
  const [lastModelId, setLastModelId] = useState(model?.id);
  const [leaving, startLeaving] = useTransition();
  const [hold, setHold] = useState<ClientHold | undefined>(() =>
    clientHold(model?.hold),
  );
  const [notMeHold, setNotMeHold] = useState<
    { decisionId: string; until: number } | undefined
  >(() => clientNotMeHold(model?.notMeHold));
  const [optimisticOutcome, setOptimisticOutcome] = useState<
    OptimisticOutcome | undefined
  >();
  const [failedWrite, setFailedWrite] = useState<FailedWrite>();
  const currentFailedWrite =
    failedWrite?.requestId === model?.id ? failedWrite : undefined;
  const failedDecline =
    currentFailedWrite?.intent.kind === "decline" &&
    currentFailedWrite.intent.reason;
  const [error, setError] = useState<ClientError>();
  const [errorCode, setErrorCode] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [drafts, setDrafts] = useState<Readonly<Record<string, string>>>(() =>
    viewer && model
      ? readMemoryDrafts(draftOwnerOf(viewer, variant, model))
      : {},
  );
  const [heldOptionRequestId, setHeldOptionRequestId] = useState<string>();
  const [acceptedAnswer, setAcceptedAnswer] = useState<{
    requestId: string;
    text?: string;
  }>();
  const [settled, setSettled] = useState<
    Readonly<Record<string, SettledProposal>>
  >({});
  const latestModel = useRef(model);
  const lastDraftTargetRef = useRef<
    { owner: MemoryDraftOwner; id: string } | undefined
  >(undefined);
  const writeTokenRef = useRef(0);
  useLayoutEffect(() => {
    latestModel.current = model;
    if (model && viewer) {
      lastDraftTargetRef.current = {
        owner: draftOwnerOf(viewer, variant, model),
        id: model.id,
      };
    }
  }, [model, variant, viewer]);

  if (tracked !== model) {
    const previousModel = tracked;
    setTracked(model);
    if (model) {
      if (!lastModelId && viewer) {
        const saved = readMemoryDrafts(draftOwnerOf(viewer, variant, model));
        if (Object.keys(saved).length)
          setDrafts((prior) => ({ ...saved, ...prior }));
      } else if (lastModelId && lastModelId !== model.id) {
        setBusy(false);
        setError(undefined);
        setErrorCode(undefined);
        setFailedWrite(undefined);
        setHeldOptionRequestId(undefined);
        setAcceptedAnswer(undefined);
        if (viewer && previousModel)
          clearMemoryDraft(
            draftOwnerOf(viewer, variant, previousModel),
            lastModelId,
          );
        setDrafts((prior) =>
          lastModelId in prior
            ? Object.fromEntries(
                Object.entries(prior).filter(([id]) => id !== lastModelId),
              )
            : prior,
        );
        setSettled({});
      } else if (model.status !== "pending" && !failedDecline) {
        setFailedWrite(undefined);
      }
      if (heldOptionRequestId === model.id) {
        if (model.status !== "pending") {
          setHeldOptionRequestId(undefined);
          setAcceptedAnswer({ requestId: model.id });
          if (viewer)
            clearMemoryDraft(draftOwnerOf(viewer, variant, model), model.id);
          setDrafts((prior) =>
            model.id in prior
              ? Object.fromEntries(
                  Object.entries(prior).filter(([id]) => id !== model.id),
                )
              : prior,
          );
        } else if (!model.hold) {
          setHeldOptionRequestId(undefined);
          if (
            acceptedAnswer?.requestId === model.id &&
            acceptedAnswer.text === undefined
          )
            setAcceptedAnswer(undefined);
        }
      } else if (
        acceptedAnswer?.requestId === model.id &&
        acceptedAnswer.text === undefined &&
        model.status === "pending" &&
        !model.hold
      ) {
        setAcceptedAnswer(undefined);
      }
      if (lastModelId !== model.id) setLastModelId(model.id);
    }
    setHold(clientHold(model?.hold));
    setNotMeHold(clientNotMeHold(model?.notMeHold));
    setOptimisticOutcome(undefined);
  }

  const holdMove = useContext(HoldMove);
  const keepingWork =
    (model?.status === "pending" && hold !== undefined) ||
    notMeHold !== undefined ||
    (currentFailedWrite !== undefined &&
      (model?.status === "pending" || Boolean(closed && failedDecline)));
  useEffect(
    () => (keepingWork ? holdMove() : undefined),
    [keepingWork, holdMove],
  );

  useEffect(() => {
    if (!hold) return;
    const timer = setTimeout(() => {
      setHold(undefined);
      refresh();
    }, holdDelay(hold.until));
    return () => {
      clearTimeout(timer);
    };
  }, [hold, refresh]);

  useEffect(() => {
    if (!notMeHold) return;
    const timer = setTimeout(() => {
      setNotMeHold(undefined);
      refresh();
    }, holdDelay(notMeHold.until));
    return () => {
      clearTimeout(timer);
    };
  }, [notMeHold, refresh]);

  const closeDrawer = useCallback(() => {
    writeTokenRef.current++;
    const closingModel = latestModel.current;
    const closingTarget =
      closingModel && viewer
        ? {
            owner: draftOwnerOf(viewer, variant, closingModel),
            id: closingModel.id,
          }
        : lastDraftTargetRef.current;
    latestModel.current = undefined;
    lastDraftTargetRef.current = undefined;
    if (closingTarget) {
      const { owner, id: closingId } = closingTarget;
      clearMemoryDraft(owner, closingId);
      setDrafts((prior) =>
        closingId in prior
          ? Object.fromEntries(
              Object.entries(prior).filter(([id]) => id !== closingId),
            )
          : prior,
      );
    }
    setBusy(false);
    setError(undefined);
    setErrorCode(undefined);
    setFailedWrite(undefined);
    setHeldOptionRequestId(undefined);
    setAcceptedAnswer(undefined);
    setSettled({});
    setLastModelId(undefined);
    startLeaving(() => {
      if (onClose) {
        onClose();
        return;
      }
      const next = new URLSearchParams(window.location.search);
      next.delete("request");
      const query = next.toString();
      router.replace(query ? `${pathname}?${query}` : pathname, {
        scroll: false,
      });
    });
  }, [onClose, pathname, router, variant, viewer]);

  if (!model) {
    if (!failure) return null;
    return (
      <FailedRequestDrawer
        phone={phone}
        open={!leaving}
        detail={
          failure.detail ??
          t("web.requests.read.unavailable", { brand: t("brand") })
        }
        back={back?.label}
        onClose={closeDrawer}
        onRetry={refresh}
        finalFocus={finalFocus}
      />
    );
  }

  const currentModel = model;
  const activeHold = currentModel.status === "pending" ? hold : undefined;
  const renderedOptimistic: Outcome | undefined = optimisticOutcome
    ? {
        verb: optimisticOutcome.verb,
        answer: optimisticOutcome.answer,
        message:
          optimisticOutcome.reason !== undefined
            ? t("web.requestPages.focused.declineOutcome", {
                verb: optimisticOutcome.verb,
                reason: `\u2068${optimisticOutcome.reason}\u2069`,
              })
            : undefined,
      }
    : undefined;
  const outcome =
    renderedOptimistic ?? holdOutcome(activeHold, currentModel.outcome);

  async function runWrite(intent: WriteIntent, idempotencyKey: string) {
    if (closed) return;
    const targetId = currentModel.id;
    const targetOwner = viewer
      ? draftOwnerOf(viewer, variant, currentModel)
      : undefined;
    const token = ++writeTokenRef.current;
    const isCurrent = () =>
      latestModel.current?.id === targetId && writeTokenRef.current === token;
    setBusy(true);
    setError(undefined);
    setErrorCode(undefined);
    try {
      const result = await networkResult(() =>
        sendDecision(currentModel.writeTarget, intent, idempotencyKey),
      );
      if (!isCurrent()) return;

      if (!result.ok) {
        if (result.code === "unavailable") {
          setFailedWrite({
            requestId: targetId,
            intent,
            idempotencyKey,
            error: {
              messageKey: result.messageKey,
              detail: result.detail,
              fallback: "decision",
            },
          });
          return;
        }
        setFailedWrite(undefined);
        setErrorCode(result.code);
        setError({
          messageKey: result.messageKey,
          detail: result.detail,
          fallback: "decision",
        });
        if (
          refreshErrorCodes.has(result.code) ||
          intent.kind === "approve_knowledge" ||
          intent.kind === "decline_knowledge"
        ) {
          if (intent.kind === "undo") {
            setHold(undefined);
            setHeldOptionRequestId(undefined);
          }
          router.refresh();
        }
        return;
      }

      setFailedWrite(undefined);
      switch (intent.kind) {
        case "undo":
          setHold(undefined);
          setHeldOptionRequestId(undefined);
          setOptimisticOutcome(undefined);
          setAcceptedAnswer(undefined);
          router.refresh();
          return;
        case "option": {
          const nextHold = holdFromResult(result.value);
          if (nextHold) {
            setHold(nextHold);
            setHeldOptionRequestId(targetId);
            setOptimisticOutcome({
              verb: "Answered",
              answer: nextHold.optionLabel,
            });
            return;
          }
          setHeldOptionRequestId(undefined);
          setAcceptedAnswer({ requestId: targetId });
          if (targetOwner) clearMemoryDraft(targetOwner, targetId);
          setDrafts((prior) =>
            targetId in prior
              ? Object.fromEntries(
                  Object.entries(prior).filter(([id]) => id !== targetId),
                )
              : prior,
          );
          setOptimisticOutcome({ verb: "Answered", answer: intent.label });
          router.refresh();
          return;
        }
        case "text": {
          const sentText = intent.text.trim();
          setAcceptedAnswer({ requestId: targetId, text: sentText });
          setDrafts((prior) => {
            if (prior[targetId]?.trim() !== sentText) return prior;
            if (targetOwner) clearMemoryDraft(targetOwner, targetId);
            return Object.fromEntries(
              Object.entries(prior).filter(([id]) => id !== targetId),
            );
          });
          setOptimisticOutcome({ verb: "Answered", answer: intent.text });
          router.refresh();
          return;
        }
        case "approve":
          setOptimisticOutcome({
            verb: "Approved",
            answer: currentModel.request.question,
          });
          router.refresh();
          return;
        case "decline": {
          const verb = intent.dismiss ? "Dismissed" : "Declined";
          setOptimisticOutcome({
            verb,
            answer: currentModel.request.question,
            reason: intent.reason || undefined,
          });
          router.refresh();
          return;
        }
        case "approve_knowledge":
        case "decline_knowledge": {
          const value = result.value;
          if ("kind" in value && value.kind === "waiting") {
            const messageKey =
              "messageKey" in value && typeof value.messageKey === "string"
                ? (value.messageKey as Parameters<Translate>[0])
                : undefined;
            setError({
              messageKey,
              detail:
                "detail" in value && typeof value.detail === "string"
                  ? value.detail
                  : undefined,
              fallback: "decision",
            });
            router.refresh();
            return;
          }
          const state =
            intent.kind === "approve_knowledge" ? "approved" : "declined";
          const review = currentModel.request.review;
          const proposal =
            review?.kind === "knowledge"
              ? review.proposals.find(({ id }) => id === intent.proposal)
              : undefined;
          if (proposal && review?.kind === "knowledge")
            setSettled((previous) => ({
              ...previous,
              [proposal.id]: {
                ...proposal,
                state,
                ...(review.entries ? { entries: review.entries } : {}),
              },
            }));
          router.refresh();
          return;
        }
      }
    } finally {
      if (writeTokenRef.current === token) setBusy(false);
    }
  }

  function submitIntent(intent: WriteIntent) {
    if (busy) return;
    const key =
      currentFailedWrite && sameWriteIntent(currentFailedWrite.intent, intent)
        ? currentFailedWrite.idempotencyKey
        : newIdempotencyKey();
    void runWrite(intent, key);
  }

  function handleUndo() {
    if (!activeHold || busy) return;
    const intent = undoIntent(currentModel);
    if (intent) submitIntent(intent);
  }

  function handleDecision(
    verb: string,
    answer: string,
    _pointer?: boolean,
    details?: DecisionDetails,
  ) {
    if (busy) return;
    const intent = decisionIntent(currentModel, verb, answer, details);
    if (intent) submitIntent(intent);
  }

  async function runNotMe(decisionId: string, phase: "hold" | "undo") {
    const space = currentModel.writeTarget.space;
    if (!space || busy || closed) return;
    setBusy(true);
    setError(undefined);
    setErrorCode(undefined);
    try {
      const result = await notMeRequestAction({
        namespace: currentModel.writeTarget.namespace,
        space,
        request: currentModel.writeTarget.request,
        decision: decisionId,
        phase,
        idempotencyKey: newIdempotencyKey(),
      });
      if (!result.ok) {
        setError({
          messageKey: result.messageKey,
          detail: result.detail,
          fallback: "notMe",
        });
        if (refreshErrorCodes.has(result.code)) {
          if (phase === "undo") setNotMeHold(undefined);
          refresh();
        }
        return;
      }
      if (result.value.kind !== "write") return;
      const held = result.value.value.hold;
      if (
        phase === "hold" &&
        held?.kind === "not_me" &&
        held.state === "held"
      ) {
        const remainingMs = Math.max(
          0,
          Date.parse(held.deadline) - Date.parse(held.server_time),
        );
        setNotMeHold({ decisionId, until: Date.now() + remainingMs });
        return;
      }
      if (phase === "undo") {
        setNotMeHold(undefined);
        refresh();
      }
    } catch {
      setError({ fallback: "notMe" });
    } finally {
      setBusy(false);
    }
  }

  const request = withSettledProposals(
    currentModel.request,
    currentModel.status,
    settled,
  );
  const knowledgeReview: KnowledgeReviewActions | undefined =
    !closed && currentModel.status === "pending"
      ? {
          approve: (id) => {
            if (settled[id]) return undefined;
            const hash = currentModel.knowledge[id]?.approve;
            return hash
              ? () => {
                  if (!busy)
                    submitIntent({
                      kind: "approve_knowledge",
                      proposal: id,
                      hash,
                    });
                }
              : undefined;
          },
          decline: (id) => {
            if (settled[id]) return undefined;
            const hash = currentModel.knowledge[id]?.decline;
            return hash
              ? (_reason, details) => {
                  if (!busy)
                    submitIntent({
                      kind: "decline_knowledge",
                      proposal: id,
                      hash,
                      selectedId: details?.reasonChoice ?? null,
                      text: details?.reasonText,
                    });
                }
              : undefined;
          },
        }
      : undefined;

  const recovery =
    currentFailedWrite &&
    ((!closed && currentModel.status === "pending") ||
      (closed && failedDecline)) ? (
      <FocusedRequestRecovery
        detail={
          closed
            ? undefined
            : (showClientError(t, currentFailedWrite.error) ??
              requestUnavailable(t))
        }
        unsentLabel={
          currentFailedWrite.intent.kind === "text"
            ? t("web.requestPages.focused.unsentAnswer")
            : currentFailedWrite.intent.kind === "decline" &&
                currentFailedWrite.intent.reason
              ? t("web.requestPages.focused.unsentReason")
              : undefined
        }
        unsentText={
          currentFailedWrite.intent.kind === "text"
            ? currentFailedWrite.intent.text
            : currentFailedWrite.intent.kind === "decline"
              ? currentFailedWrite.intent.reason
              : undefined
        }
        busy={busy}
        phone={phone}
        onRetry={
          closed
            ? undefined
            : () => {
                if (busy) return;
                void runWrite(
                  currentFailedWrite.intent,
                  currentFailedWrite.idempotencyKey,
                );
              }
        }
      />
    ) : undefined;

  const renderedError = showClientError(t, error);
  const displayedError =
    errorCode === "request.already_decided"
      ? (currentModel.staleDecisionText ??
        (renderedError
          ? normalizeAlreadyDecidedText(renderedError)
          : undefined))
      : renderedError;

  const receipt = closed
    ? currentModel.receipt
    : notMeHold
      ? {
          words: t("web.requests.notMe.takenBack"),
          when: currentModel.receipt?.when ?? "",
          action: {
            label: t("web.requests.notMe.undo"),
            run: () => {
              void runNotMe(notMeHold.decisionId, "undo");
            },
          },
        }
      : currentModel.receipt && currentModel.notMe?.mode === "hold"
        ? {
            ...currentModel.receipt,
            action: {
              label: t("web.requests.notMe.notMe"),
              run: () => {
                const target = currentModel.notMe;
                if (target) void runNotMe(target.decisionId, "hold");
              },
            },
          }
        : currentModel.receipt;

  const view = (
    <FocusedRequestView
      variant={variant}
      open={variant === "drawer" ? !leaving : undefined}
      onClose={variant === "drawer" ? closeDrawer : undefined}
      request={request}
      knowledgeReview={knowledgeReview}
      actor={currentModel.actor}
      space={currentModel.space}
      provenance={currentModel.provenance}
      outcome={outcome}
      receipt={receipt}
      notice={currentModel.notice}
      held={activeHold ? { until: activeHold.until } : undefined}
      onUndo={!closed && activeHold ? handleUndo : undefined}
      onDecision={handleDecision}
      isDecisionAllowed={(verb) =>
        !closed &&
        currentModel.status === "pending" &&
        !activeHold &&
        !optimisticOutcome &&
        currentModel.allowedVerbs.includes(verb)
      }
      actionsSuspended={busy || Boolean(closed)}
      writesClosed={Boolean(closed)}
      answerSent={acceptedAnswer?.requestId === currentModel.id}
      sentAnswerText={
        acceptedAnswer?.requestId === currentModel.id
          ? acceptedAnswer.text
          : undefined
      }
      written={drafts[currentModel.id]}
      onWrite={(text) => {
        if (viewer)
          writeMemoryDraft(
            draftOwnerOf(viewer, variant, currentModel),
            currentModel.id,
            text,
          );
        setDrafts((prior) =>
          prior[currentModel.id] === text
            ? prior
            : { ...prior, [currentModel.id]: text },
        );
      }}
      navigation={{ ...navigation, onNavigate }}
      phone={phone}
      error={displayedError}
      recovery={recovery}
      readOnlyHint={currentModel.readOnlyHint}
      back={back}
      finalFocus={finalFocus}
    />
  );
  return (
    <>
      {variant === "page" && currentModel.writeTarget.space && (
        <Opening
          namespace={currentModel.writeTarget.namespace}
          space={currentModel.writeTarget.space}
          object={{ kind: "request", id: currentModel.writeTarget.request }}
        />
      )}
      {currentModel.waitsOnReader && (
        <OpenedSignal
          namespace={currentModel.writeTarget.namespace}
          request={currentModel.writeTarget.request}
        />
      )}
      {view}
    </>
  );
}
