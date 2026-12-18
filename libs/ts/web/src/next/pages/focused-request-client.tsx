"use client";

import { usePathname, useRouter } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { newIdempotencyKey } from "../../shell/action-result";
import { useAppNavigate } from "../../shell/navigation";
import type { RouteNavigation } from "../../shell/route-navigation";
import type {
  DecisionDetails,
  Outcome,
} from "../../views/spaces/requests/request";
import {
  FocusedRequestRecovery,
  FocusedRequestView,
} from "../../views/spaces/requests/focused-request/focused-request-view";
import { answerRequestAction, decideApprovalAction } from "../actions/request";
import { networkResult } from "./network-result";
import type {
  FocusedRequestHold,
  FocusedRequestModel,
} from "./request-projection";
import { usePhone } from "./use-phone";

const requestUnavailable = "Lorebay couldn’t record that decision. Try again.";

function normalizeAlreadyDecidedText(detail: string): string {
  return detail
    .replaceAll(" CLI, Lorebay CLI ", " via CLI ")
    .replace(/ CLI, ([^:]+?) at (\d{2}:\d{2}):/u, " via CLI ($1) at $2:")
    .replace(/ CLI at (\d{2}:\d{2}):/u, " via CLI at $1:");
}

const refreshErrorCodes = new Set([
  "request.version_changed",
  "request.already_decided",
  "request.already_withdrawn",
  "request.already_stale",
  "access.forbidden",
  "access.role_not_allowed",
  "request.not_decider",
  "not_found.generic",
]);

type ClientHold = {
  optionId: string;
  optionLabel: string;
  until: number;
};

type WriteIntent =
  | { kind: "undo"; version: number }
  | { kind: "option"; optionId: string; label: string; version: number }
  | { kind: "text"; text: string; version: number }
  | { kind: "approve"; version: number }
  | { kind: "decline"; reason?: string; version: number };

type FailedWrite = {
  intent: WriteIntent;
  idempotencyKey: string;
  detail: string;
};

function clientHold(
  hold: FocusedRequestHold | undefined,
): ClientHold | undefined {
  if (!hold) return undefined;
  return {
    optionId: hold.optionId,
    optionLabel: hold.optionLabel,
    until: Date.now() + hold.remainingMs,
  };
}

function sameWriteIntent(
  left: WriteIntent | undefined,
  right: WriteIntent,
): boolean {
  if (!left || left.kind !== right.kind || left.version !== right.version) {
    return false;
  }
  switch (right.kind) {
    case "undo":
    case "approve":
      return true;
    case "option":
      return left.kind === "option" && left.optionId === right.optionId;
    case "text":
      return left.kind === "text" && left.text === right.text;
    case "decline":
      return left.kind === "decline" && left.reason === right.reason;
  }
}

function holdFromResult(result: {
  hold?:
    | {
        kind: string;
        state: string;
        option?: { id: string; label: string };
        deadline?: string;
        server_time?: string;
      }
    | null
    | undefined;
}): ClientHold | undefined {
  const hold = result.hold;
  if (
    !hold ||
    hold.kind !== "pick" ||
    hold.state !== "held" ||
    !hold.option ||
    !hold.deadline ||
    !hold.server_time
  )
    return undefined;
  const remaining = Math.max(
    0,
    Date.parse(hold.deadline) - Date.parse(hold.server_time),
  );
  return {
    optionId: hold.option.id,
    optionLabel: hold.option.label,
    until: Date.now() + remaining,
  };
}

export function FocusedRequestClient({
  variant,
  model,
  navigation,
  phone: phoneOverride,
  back,
  onClose,
}: {
  variant: "page" | "drawer";
  model: FocusedRequestModel | undefined;
  navigation: RouteNavigation;
  phone?: boolean;
  back?: { href: string; label: string };
  onClose?: () => void;
}) {
  const router = useRouter();
  const pathname = usePathname();
  const onNavigate = useAppNavigate();
  const mediaPhone = usePhone();
  const phone = phoneOverride ?? mediaPhone;

  const [tracked, setTracked] = useState(model);
  const [closing, setClosing] = useState(false);
  const [hold, setHold] = useState<ClientHold | undefined>(() =>
    clientHold(model?.hold),
  );
  const [optimisticOutcome, setOptimisticOutcome] = useState<
    Outcome | undefined
  >();
  const [failedWrite, setFailedWrite] = useState<FailedWrite>();
  const [error, setError] = useState<string>();
  const [errorCode, setErrorCode] = useState<string>();
  const [busy, setBusy] = useState(false);

  if (tracked !== model) {
    setTracked(model);
    if (tracked?.id !== model?.id) {
      setClosing(false);
      setError(undefined);
      setErrorCode(undefined);
      setFailedWrite(undefined);
    } else if (model?.status !== "pending") {
      setFailedWrite(undefined);
    }
    setHold(clientHold(model?.hold));
    setOptimisticOutcome(undefined);
  }

  useEffect(() => {
    if (!hold) return;
    const delay = Math.max(0, hold.until - Date.now()) + 150;
    const timer = setTimeout(() => {
      setHold(undefined);
      router.refresh();
    }, delay);
    return () => {
      clearTimeout(timer);
    };
  }, [hold, router]);

  const closeDrawer = useCallback(() => {
    setClosing(true);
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
  }, [onClose, pathname, router]);

  if (!model) return null;

  const currentModel = model;
  const activeHold = currentModel.status === "pending" ? hold : undefined;
  const outcome =
    optimisticOutcome ??
    (activeHold
      ? { verb: "Answered", answer: activeHold.optionLabel }
      : currentModel.outcome);

  async function runWrite(intent: WriteIntent, idempotencyKey: string) {
    setBusy(true);
    setError(undefined);
    setErrorCode(undefined);
    try {
      const result = await networkResult(async () => {
        switch (intent.kind) {
          case "undo":
            return answerRequestAction({
              ...currentModel.writeTarget,
              undo: true,
              version: intent.version,
              idempotencyKey,
            });
          case "option":
            return answerRequestAction({
              ...currentModel.writeTarget,
              option: intent.optionId,
              version: intent.version,
              idempotencyKey,
            });
          case "text":
            return answerRequestAction({
              ...currentModel.writeTarget,
              text: intent.text,
              version: intent.version,
              idempotencyKey,
            });
          case "approve":
            return decideApprovalAction({
              ...currentModel.writeTarget,
              operation: "approve_request",
              version: intent.version,
              idempotencyKey,
            });
          case "decline":
            return decideApprovalAction({
              ...currentModel.writeTarget,
              operation: "decline_request",
              reason: intent.reason,
              version: intent.version,
              idempotencyKey,
            });
        }
      }, requestUnavailable);

      if (!result.ok) {
        if (result.code === "unavailable") {
          setFailedWrite({
            intent,
            idempotencyKey,
            detail: result.detail ?? requestUnavailable,
          });
          return;
        }
        setFailedWrite(undefined);
        setErrorCode(result.code);
        setError(result.detail ?? requestUnavailable);
        if (refreshErrorCodes.has(result.code)) {
          if (intent.kind === "undo") setHold(undefined);
          router.refresh();
        }
        return;
      }

      setFailedWrite(undefined);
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
              verb: "Answered",
              answer: nextHold.optionLabel,
            });
            return;
          }
          setOptimisticOutcome({ verb: "Answered", answer: intent.label });
          router.refresh();
          return;
        }
        case "text":
          setOptimisticOutcome({ verb: "Answered", answer: intent.text });
          router.refresh();
          return;
        case "approve":
          setOptimisticOutcome({
            verb: "Approved",
            answer: currentModel.request.question,
          });
          router.refresh();
          return;
        case "decline":
          setOptimisticOutcome({
            verb: "Declined",
            answer: currentModel.request.question,
            message: intent.reason ? `Declined · ${intent.reason}` : undefined,
          });
          router.refresh();
          return;
      }
    } finally {
      setBusy(false);
    }
  }

  function submitIntent(intent: WriteIntent) {
    if (busy) return;
    const key =
      failedWrite && sameWriteIntent(failedWrite.intent, intent)
        ? failedWrite.idempotencyKey
        : newIdempotencyKey();
    void runWrite(intent, key);
  }

  function handleUndo() {
    const version = currentModel.decisionVersions.answer;
    if (!activeHold || busy || version === undefined) return;
    submitIntent({ kind: "undo", version });
  }

  function handleDecision(
    verb: string,
    answer: string,
    _pointer?: boolean,
    details?: DecisionDetails,
  ) {
    if (busy || !currentModel.allowedVerbs.includes(verb)) return;

    if (verb === "Answered") {
      const version = currentModel.decisionVersions.answer;
      if (version === undefined) return;
      const pickedOptionId = details?.pickedOptionId;
      if (pickedOptionId !== undefined) {
        submitIntent({
          kind: "option",
          optionId: pickedOptionId,
          label: answer,
          version,
        });
      } else {
        submitIntent({ kind: "text", text: answer, version });
      }
      return;
    }

    if (verb === "Approved" || verb === "Declined") {
      const declineReason =
        verb === "Declined" ? details?.reason?.trim() : undefined;
      const version =
        verb === "Approved"
          ? currentModel.decisionVersions.approve
          : currentModel.decisionVersions.decline;
      if (version === undefined) return;
      if (verb === "Approved") {
        submitIntent({ kind: "approve", version });
      } else {
        submitIntent({
          kind: "decline",
          reason: declineReason || undefined,
          version,
        });
      }
    }
  }

  const recovery = failedWrite ? (
    <FocusedRequestRecovery
      detail={failedWrite.detail}
      unsentLabel={
        failedWrite.intent.kind === "text"
          ? "Unsent answer"
          : failedWrite.intent.kind === "decline" && failedWrite.intent.reason
            ? "Unsent reason"
            : undefined
      }
      unsentText={
        failedWrite.intent.kind === "text"
          ? failedWrite.intent.text
          : failedWrite.intent.kind === "decline"
            ? failedWrite.intent.reason
            : undefined
      }
      busy={busy}
      phone={phone}
      onRetry={() => {
        if (busy) return;
        void runWrite(failedWrite.intent, failedWrite.idempotencyKey);
      }}
    />
  ) : undefined;

  const displayedError =
    errorCode === "request.already_decided"
      ? (currentModel.staleDecisionText ??
        (error ? normalizeAlreadyDecidedText(error) : undefined))
      : error;

  return (
    <FocusedRequestView
      variant={variant}
      open={variant === "drawer" ? !closing : undefined}
      onClose={variant === "drawer" ? closeDrawer : undefined}
      request={currentModel.request}
      actor={currentModel.actor}
      space={currentModel.space}
      provenance={currentModel.provenance}
      outcome={outcome}
      receipt={currentModel.receipt}
      notice={currentModel.notice}
      held={activeHold ? { until: activeHold.until } : undefined}
      onUndo={activeHold ? handleUndo : undefined}
      onDecision={handleDecision}
      isDecisionAllowed={(verb) =>
        currentModel.status === "pending" &&
        !activeHold &&
        !optimisticOutcome &&
        currentModel.allowedVerbs.includes(verb)
      }
      actionsSuspended={busy}
      navigation={{ ...navigation, onNavigate }}
      phone={phone}
      error={displayedError}
      recovery={recovery}
      readOnlyHint={currentModel.readOnlyHint}
      back={back}
    />
  );
}
