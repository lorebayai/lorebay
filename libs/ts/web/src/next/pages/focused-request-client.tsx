"use client";

import type { WritesClosed } from "../../api/space-settings";
import { useProposalNotMe } from "./proposal-not-me";

import { useFormats } from "@lorebay/ui/format";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { usePathname, useRouter } from "next/navigation";
import {
  useCallback,
  useContext,
  useEffect,
  useState,
  useTransition,
  type ReactNode,
} from "react";
import { useForgetKeptDraft } from "../../shell/kept-draft";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import { OpenedSignal, Opening } from "../../shell/opening";
import { RecentVisit } from "../../shell/recent-visits";
import { FrameWebBase } from "../../shell/app-frame";
import {
  basedRouteHref,
  routeIsVisible,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { unnamedComputer } from "../../views/account/accounts/sign-in/unnamed-computer";
import { nextWaitingRequest, notMeRequestAction } from "../actions/request";
import type {
  ClosedQuestion,
  DecisionDetails,
  Outcome,
  Request,
} from "../../views/spaces/requests/request";
import {
  FailedRequestDrawer,
  FocusedRequestView,
} from "../../views/spaces/requests/focused-request/focused-request-view";
import {
  TakeBackDialog,
  useNotMeMessages,
} from "../../views/spaces/requests/take-back-dialog";
import type { KnowledgeReviewActions } from "../../views/spaces/requests/waiting-on-you/review-evidence";
import type { DecisionReview } from "../../api/decision-review";
import { mergeKnowledgeEntries } from "./inbox-projection";
import { HoldMove } from "../layouts/moved-address";
import { useDecisionOutcomes } from "./request-held";
import {
  clientHold,
  clientNotMeHold,
  closedCardFor,
  closedQuestionReason,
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
  when?: string;
  verb: string;
  answer: string;
  reason?: string;
};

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
    if (proposal.state !== "open" || proposal.takenBackBy) return proposal;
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
  closed,
  navigation,
  phone: phoneOverride,
  back,
  onClose,
  finalFocus,
  inboxPaneDetails,
  erasableProposals,
}: {
  variant: "page" | "drawer";
  model: FocusedRequestModel | undefined;
  /** The request couldn't be read, so the drawer offers to read it again. */
  failure?: { detail?: string };
  closed?: WritesClosed;
  navigation: RouteNavigation;
  phone?: boolean;
  back?: { href: string; label: string };
  onClose?: () => void;
  finalFocus?: string;
  inboxPaneDetails?: ReactNode;
  erasableProposals?: Readonly<
    Record<
      string,
      { label?: string; render: (onErased: () => void) => ReactNode }
    >
  >;
}) {
  const t = useTranslations();
  const fmt = useFormats();
  const webBase = useContext(FrameWebBase);
  const inboxHref = routeIsVisible(navigation, "inbox")
    ? basedRouteHref(webBase, "inbox")
    : undefined;
  const notMeMessages = useNotMeMessages();
  const forgetDraft = useForgetKeptDraft();
  const router = useRouter();
  const refresh = useAppRefresh();
  const pathname = usePathname();
  const onNavigate = useAppNavigate();
  const mediaPhone = usePhone();
  const phone = phoneOverride ?? mediaPhone;

  const [tracked, setTracked] = useState(model);
  const [leaving, startLeaving] = useTransition();
  const [hold, setHold] = useState<ClientHold | undefined>(() =>
    clientHold(model?.hold),
  );
  // Once its count ends, a held Not me stays without its Undo until a new read.
  const [notMeHold, setNotMeHold] = useState<
    { id: string; decisionId: string; until?: number } | undefined
  >(() => clientNotMeHold(model?.notMeHold));
  const heldNotes = useDecisionOutcomes(model?.writeTarget.namespace ?? "");
  const [notMePreview, setNotMePreview] = useState<{
    decisionId: string;
    items: unknown[];
  }>();
  const [notMeDialogOutcome, setNotMeDialogOutcome] = useState<
    | { kind: "refused" }
    | { kind: "failed"; messageKey?: Parameters<Translate>[0]; detail?: string }
  >();
  const [optimisticOutcome, setOptimisticOutcome] = useState<
    OptimisticOutcome | undefined
  >();
  const [acceptedSend, setAcceptedSend] = useState<string>();
  const [recordedDecision, setRecordedDecision] = useState<string>();
  const [closedCard, setClosedCard] = useState<
    (ClosedQuestion & { id: string }) | undefined
  >(() =>
    model &&
    model.status !== "pending" &&
    (model.request.kind === "Question" || model.request.kind === "Approval") &&
    (model.status === "withdrawn" || model.status === "stale")
      ? closedCardFor(model.id, model.status, model.request.asker)
      : undefined,
  );
  const [nextWaiting, setNextWaiting] = useState<{
    forRequest: string;
    id: string;
    title?: string;
  }>();
  const nextFrom = model?.id;
  const nextNamespace = model?.writeTarget.namespace;
  const simple =
    model &&
    (model.request.kind === "Question" ||
      (model.request.kind === "Approval" &&
        !model.request.review &&
        !model.request.ownAgentApproval));
  const canLookAhead = Boolean(
    inboxHref &&
    simple &&
    (model.status !== "pending" || optimisticOutcome || closedCard),
  );
  useEffect(() => {
    if (!canLookAhead || !nextFrom || !nextNamespace) return;
    let active = true;
    void nextWaitingRequest(nextNamespace, nextFrom).then(
      (next) => {
        if (active)
          setNextWaiting(next ? { forRequest: nextFrom, ...next } : undefined);
      },
      () => {
        if (active) setNextWaiting(undefined);
      },
    );
    return () => {
      active = false;
    };
  }, [canLookAhead, nextFrom, nextNamespace]);
  const [error, setError] = useState<ClientError>();
  const [errorCode, setErrorCode] = useState<string>();
  const [errorIntent, setErrorIntent] = useState<WriteIntent["kind"]>();
  const [busy, setBusy] = useState(false);
  const [settled, setSettled] = useState<
    Readonly<Record<string, SettledProposal>>
  >({});

  if (tracked !== model) {
    setTracked(model);
    if (tracked?.id !== model?.id) {
      setError(undefined);
      setErrorCode(undefined);
      setErrorIntent(undefined);
      setAcceptedSend(undefined);
      setRecordedDecision(undefined);
      setClosedCard(undefined);
      setNotMePreview(undefined);
      setNotMeDialogOutcome(undefined);
      setSettled({});
    } else {
      if (
        model &&
        tracked?.status === "pending" &&
        model.status !== "pending" &&
        (model.request.kind === "Question" ||
          model.request.kind === "Approval") &&
        (model.status === "withdrawn" ||
          (!busy &&
            acceptedSend !== model.id &&
            !optimisticOutcome &&
            !hold &&
            !heldNotes.locked(model.id) &&
            recordedDecision !== model.id))
      ) {
        setClosedCard(
          closedCardFor(
            model.id,
            model.status === "withdrawn"
              ? "withdrawn"
              : model.status === "stale"
                ? "stale"
                : "decided",
            model.request.asker,
          ),
        );
      }
      if (
        model?.erasedKnowledge &&
        (errorIntent === "approve_knowledge" ||
          errorIntent === "decline_knowledge")
      ) {
        setError(undefined);
        setErrorCode(undefined);
        setErrorIntent(undefined);
      }
    }
    setHold(clientHold(model?.hold));
    setNotMeHold(clientNotMeHold(model?.notMeHold));
    setOptimisticOutcome(undefined);
  }

  const holdMove = useContext(HoldMove);
  const keepingWork =
    (model?.status === "pending" && hold !== undefined) ||
    notMeHold?.until !== undefined ||
    heldNotes.lost.size > 0;
  useEffect(
    () => (keepingWork ? holdMove() : undefined),
    [keepingWork, holdMove],
  );

  useEffect(() => {
    if (!hold) return;
    const timer = setTimeout(() => {
      // The server records the answer now, whether or not this read gets through.
      setHold(undefined);
      setOptimisticOutcome({ verb: "Answered", answer: hold.optionLabel });
      refresh();
    }, holdDelay(hold.until));
    return () => {
      clearTimeout(timer);
    };
  }, [hold, refresh]);

  useEffect(() => {
    if (notMeHold?.until === undefined) return;
    const timer = setTimeout(() => {
      setNotMeHold({ id: notMeHold.id, decisionId: notMeHold.decisionId });
      refresh();
    }, holdDelay(notMeHold.until));
    return () => {
      clearTimeout(timer);
    };
  }, [notMeHold, refresh]);

  const proposalNotMe = useProposalNotMe({
    namespace: model?.writeTarget.namespace,
    space: model?.writeTarget.space,
    selection: model?.id,
    enabled: !closed && !busy && !leaving && !closedCard,
    phone,
    refresh,
  });

  const closeDrawer = useCallback(() => {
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
  }, [onClose, pathname, router]);
  const eraseProposal =
    erasableProposals &&
    ((id: string) =>
      erasableProposals[id]?.render(() => {
        closeDrawer();
        refresh();
      }));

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
        byReader: true,
        when: optimisticOutcome.when,
        answer: optimisticOutcome.answer,
        message:
          optimisticOutcome.reason !== undefined
            ? t("web.focusedRequest.focused.declineOutcome", {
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
    setBusy(true);
    setError(undefined);
    setErrorCode(undefined);
    setErrorIntent(undefined);
    setRecordedDecision(undefined);
    const send = () =>
      sendDecision(currentModel.writeTarget, intent, idempotencyKey);
    try {
      const result = await heldNotes.run(currentModel.id, idempotencyKey, send);
      if (!result || result === "accepted") {
        if (result === "accepted") {
          if (intent.kind !== "undo") setRecordedDecision(currentModel.id);
          if (intent.kind === "decline") intent.onRecorded?.();
          setClosedCard((before) =>
            before?.id === currentModel.id && before.reason === "decided"
              ? undefined
              : before,
          );
          if (intent.kind === "decline_knowledge") intent.onRecorded?.();
          if (intent.kind === "text") setAcceptedSend(currentModel.id);
          else if (intent.kind === "undo" || intent.kind === "option")
            setAcceptedSend(undefined);
          if (intent.kind === "undo") {
            setHold(undefined);
            setOptimisticOutcome(undefined);
          }
          if (intent.kind === "text")
            forgetDraft(
              currentModel.request.recordId ?? currentModel.request.id,
            );
        }
        refresh();
        return;
      }
      if (!result.ok) {
        const closedReason =
          intent.kind !== "undo" &&
          (currentModel.request.kind === "Question" ||
            currentModel.request.kind === "Approval")
            ? closedQuestionReason(result.code)
            : undefined;
        if (closedReason) {
          setError(undefined);
          setErrorCode(undefined);
          setErrorIntent(undefined);
          setClosedCard(
            closedCardFor(
              currentModel.id,
              closedReason,
              currentModel.request.asker,
            ),
          );
          if (closedReason !== "no-access") router.refresh();
          return;
        }
        setErrorCode(result.code);
        setErrorIntent(intent.kind);
        setError({
          messageKey: result.messageKey,
          detail: result.detail,
          fallback: "decision",
        });
        refresh();
        return;
      }

      setClosedCard((before) =>
        before?.id === currentModel.id ? undefined : before,
      );
      if (intent.kind === "text")
        forgetDraft(currentModel.request.recordId ?? currentModel.request.id);
      if (intent.kind === "approve" || intent.kind === "decline")
        setRecordedDecision(currentModel.id);
      switch (intent.kind) {
        case "undo":
          setHold(undefined);
          setOptimisticOutcome(undefined);
          router.refresh();
          return;
        case "option": {
          const nextHold = holdFromResult(result.value);
          if (nextHold) {
            setHold(nextHold);
            setOptimisticOutcome({
              when: fmt.time(new Date()),
              verb: "Answered",
              answer: nextHold.optionLabel,
            });
            return;
          }
          setAcceptedSend(currentModel.id);
          setOptimisticOutcome({
            when: fmt.time(new Date()),
            verb: "Answered",
            answer: intent.label,
          });
          router.refresh();
          return;
        }
        case "text":
          setAcceptedSend(currentModel.id);
          setOptimisticOutcome({
            when: fmt.time(new Date()),
            verb: "Answered",
            answer: intent.text,
          });
          router.refresh();
          return;
        case "approve":
          setOptimisticOutcome({
            when: fmt.time(new Date()),
            verb: "Approved",
            answer: currentModel.request.question,
          });
          router.refresh();
          return;
        case "decline": {
          intent.onRecorded?.();
          const verb = intent.dismiss ? "Dismissed" : "Declined";
          setOptimisticOutcome({
            when: fmt.time(new Date()),
            verb,
            answer: currentModel.request.question,
            reason: intent.reason || undefined,
          });
          router.refresh();
          return;
        }
        case "approve_knowledge":
        case "decline_knowledge": {
          if (intent.kind === "decline_knowledge") intent.onRecorded?.();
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
          return true;
        }
      }
    } finally {
      setBusy(false);
    }
  }

  function submitIntent(intent: WriteIntent) {
    if (busy || heldNotes.locked(currentModel.id)) return;
    return runWrite(intent, newIdempotencyKey());
  }

  function handleUndo() {
    if (!activeHold || busy) return;
    const intent = undoIntent(currentModel, activeHold.id);
    if (intent) void submitIntent(intent);
  }

  function handleDecision(
    verb: string,
    answer: string,
    _pointer?: boolean,
    details?: DecisionDetails,
  ) {
    if (busy) return;
    const intent = decisionIntent(
      currentModel,
      verb,
      answer,
      details,
      activeHold?.id,
    );
    if (intent) void submitIntent(intent);
  }

  async function runNotMe(decisionId: string, phase: "hold" | "undo") {
    const space = currentModel.writeTarget.space;
    if (!space || busy || closed) return;
    setBusy(true);
    setError(undefined);
    setErrorCode(undefined);
    setErrorIntent(undefined);
    const idempotencyKey = newIdempotencyKey();
    const heldId = phase === "undo" ? notMeHold?.id : undefined;
    const send = () =>
      notMeRequestAction({
        namespace: currentModel.writeTarget.namespace,
        space,
        request: currentModel.writeTarget.request,
        decision: decisionId,
        phase,
        ...(heldId !== undefined && { held: heldId }),
        idempotencyKey,
      });
    try {
      const result = await heldNotes.run(currentModel.id, idempotencyKey, send);
      if (!result || result === "accepted") {
        if (phase === "undo" && result === "accepted") setNotMeHold(undefined);
        refresh();
        return;
      }
      if (!result.ok) {
        setError({
          messageKey: result.messageKey,
          detail: result.detail,
          fallback: "notMe",
        });
        if (refreshErrorCodes.has(result.code)) {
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
        setNotMeHold({
          id: held.id,
          decisionId,
          until: Date.now() + remainingMs,
        });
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

  async function fetchNotMePreview(space: string, decisionId: string) {
    const result = await notMeRequestAction({
      namespace: currentModel.writeTarget.namespace,
      space,
      request: currentModel.writeTarget.request,
      decision: decisionId,
      phase: "preview",
      idempotencyKey: newIdempotencyKey(),
    });
    if (!result.ok) {
      setError({
        messageKey: result.messageKey,
        detail: result.detail,
        fallback: "notMe",
      });
      if (refreshErrorCodes.has(result.code)) refresh();
      return;
    }
    if (result.value.kind === "preview") {
      setNotMePreview({ decisionId, items: result.value.items });
    }
  }

  async function requestNotMePreview(decisionId: string) {
    const space = currentModel.writeTarget.space;
    if (!space || busy || closed) return;
    setBusy(true);
    setError(undefined);
    setErrorCode(undefined);
    setErrorIntent(undefined);
    setNotMeDialogOutcome(undefined);
    try {
      await fetchNotMePreview(space, decisionId);
    } catch {
      setError({ fallback: "notMe" });
    } finally {
      setBusy(false);
    }
  }

  async function confirmNotMePreview() {
    const space = currentModel.writeTarget.space;
    if (!space || !notMePreview || busy || closed) return;
    setBusy(true);
    setNotMeDialogOutcome(undefined);
    try {
      const idempotencyKey = newIdempotencyKey();
      const result = await heldNotes.run(
        currentModel.id,
        idempotencyKey,
        () =>
          notMeRequestAction({
            namespace: currentModel.writeTarget.namespace,
            space,
            request: currentModel.writeTarget.request,
            decision: notMePreview.decisionId,
            phase: "confirm",
            preview: notMePreview.items,
            idempotencyKey,
          }),
        `not-me:request:${notMePreview.decisionId}`,
      );
      if (!result || result === "accepted") {
        if (result === "accepted") setNotMePreview(undefined);
        refresh();
        return;
      }
      if (!result.ok) {
        if (refreshErrorCodes.has(result.code)) {
          setNotMePreview(undefined);
          setError({
            messageKey: result.messageKey,
            detail: result.detail,
            fallback: "notMe",
          });
          refresh();
          return;
        }
        setNotMeDialogOutcome({
          kind: "failed",
          messageKey: result.messageKey,
          detail: result.detail,
        });
        return;
      }
      if (result.value.kind === "preview-changed") {
        if (result.value.items) {
          setNotMePreview({
            decisionId: notMePreview.decisionId,
            items: result.value.items,
          });
          setNotMeDialogOutcome({ kind: "refused" });
        } else {
          setNotMePreview(undefined);
          await fetchNotMePreview(space, notMePreview.decisionId);
        }
        return;
      }
      if (
        result.value.kind === "write" &&
        result.value.value.outcome === "done"
      ) {
        setNotMePreview(undefined);
        refresh();
      }
    } catch {
      setNotMeDialogOutcome({ kind: "failed" });
    } finally {
      setBusy(false);
    }
  }

  const request = withSettledProposals(
    currentModel.request,
    currentModel.status,
    settled,
  );
  const shownProposals = new Set(
    outcome?.knowledgeDecisions?.map(({ id }) => id) ??
      (request.review?.kind === "knowledge"
        ? request.review.proposals.map(({ id }) => id)
        : []),
  );
  const otherEraseActions = Object.entries(erasableProposals ?? {}).flatMap(
    ([id, { label }]) =>
      shownProposals.has(id)
        ? []
        : [{ id, label, action: eraseProposal?.(id) }],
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
                    void submitIntent({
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
              ? async (_reason, details) => {
                  if (busy) return false;
                  return Boolean(
                    await submitIntent({
                      kind: "decline_knowledge",
                      proposal: id,
                      hash,
                      selectedId: details?.reasonChoice ?? null,
                      text: details?.reasonText,
                      onRecorded: details?.onRecorded,
                    }),
                  );
                }
              : undefined;
          },
        }
      : undefined;

  const note = heldNotes.outcome(currentModel.id);
  const locked = heldNotes.locked(currentModel.id);
  const recovery = note && <OutcomeLine outcome={note} />;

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
          action:
            notMeHold.until === undefined
              ? undefined
              : {
                  label: t("web.requests.notMe.undo"),
                  run: () => {
                    void runNotMe(notMeHold.decisionId, "undo");
                  },
                },
        }
      : currentModel.receipt && currentModel.notMe
        ? {
            ...currentModel.receipt,
            action: {
              label: t("web.requests.notMe.notMe"),
              run: () => {
                const target = currentModel.notMe;
                if (!target) return;
                if (target.mode === "hold") {
                  void runNotMe(target.decisionId, "hold");
                } else {
                  void requestNotMePreview(target.decisionId);
                }
              },
            },
          }
        : currentModel.receipt;

  const renderedNotMeDialogOutcome: WriteOutcome | undefined =
    notMeDialogOutcome
      ? notMeDialogOutcome.kind === "refused"
        ? { kind: "refused", message: notMeMessages.previewChanged }
        : {
            kind: "failed",
            message:
              refusalText(t, notMeDialogOutcome) ?? notMeMessages.unavailable,
          }
      : undefined;

  const nextRequest =
    nextWaiting?.forRequest === currentModel.id ? nextWaiting : undefined;
  const advance = inboxHref
    ? {
        label: t(
          nextRequest
            ? "web.requests.requestDetail.nextRequest"
            : "web.requests.requestDetail.backToInbox",
        ),
        run: () => {
          const search = new URLSearchParams({
            namespace: currentModel.writeTarget.namespace,
          });
          if (nextRequest) search.set("request", nextRequest.id);
          onNavigate(`${inboxHref}?${search}`);
        },
        nextTitle: nextRequest?.title,
      }
    : back
      ? {
          label: back.label,
          run: () => {
            onNavigate(back.href);
          },
        }
      : undefined;

  const view = (
    <FocusedRequestView
      variant={variant}
      open={variant === "drawer" ? !leaving : undefined}
      onClose={variant === "drawer" ? closeDrawer : undefined}
      request={request}
      knowledgeReview={knowledgeReview}
      eraseProposal={eraseProposal}
      otherEraseActions={otherEraseActions}
      proposalNotMe={proposalNotMe.control}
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
      actionsSuspended={busy || Boolean(closed) || locked}
      writesClosed={Boolean(closed)}
      answerSent={acceptedSend === currentModel.id}
      answerMayHaveArrived={heldNotes.lost.has(currentModel.id)}
      navigation={{ ...navigation, onNavigate }}
      phone={phone}
      error={displayedError}
      recovery={recovery}
      readOnlyHint={currentModel.readOnlyHint}
      back={back}
      finalFocus={finalFocus}
      closedQuestion={
        closedCard?.id === currentModel.id ? closedCard : undefined
      }
      inboxPaneDetails={inboxPaneDetails}
      advance={advance}
    />
  );
  return (
    <>
      {currentModel.writeTarget.space && (
        <>
          {variant === "page" && (
            <Opening
              namespace={currentModel.writeTarget.namespace}
              space={currentModel.writeTarget.space}
              object={{ kind: "request", id: currentModel.writeTarget.request }}
            />
          )}
          <RecentVisit
            kind="request"
            id={currentModel.writeTarget.request}
            spaceId={currentModel.writeTarget.space}
          />
        </>
      )}
      {currentModel.waitsOnReader && (
        <OpenedSignal
          namespace={currentModel.writeTarget.namespace}
          request={currentModel.writeTarget.request}
        />
      )}
      {view}
      {proposalNotMe.dialog}
      {notMePreview && (
        <TakeBackDialog
          effects={notMePreview.items.filter(
            (item): item is string => typeof item === "string",
          )}
          phone={phone}
          pending={busy || locked}
          outcome={
            heldNotes.outcome(`not-me:request:${notMePreview.decisionId}`) ??
            renderedNotMeDialogOutcome
          }
          onConfirm={() => {
            void confirmNotMePreview();
          }}
          onClose={() => {
            setNotMePreview(undefined);
            setNotMeDialogOutcome(undefined);
          }}
        />
      )}
    </>
  );
}
