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
import { FocusedRequestView } from "../../views/spaces/requests/focused-request/focused-request-view";
import { answerRequestAction, decideApprovalAction } from "../actions/request";
import { networkResult } from "./network-result";
import type {
  FocusedRequestHold,
  FocusedRequestModel,
} from "./request-projection";
import { usePhone } from "./use-phone";

const requestUnavailable = "Lorebay couldn’t record that decision. Try again.";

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
}): FocusedRequestHold | undefined {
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

/** Interactive wrapper driving Server Actions, hold Undo timers, and URL closing for FocusedRequestView. */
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
  const [hold, setHold] = useState<FocusedRequestHold | undefined>(model?.hold);
  const [optimisticOutcome, setOptimisticOutcome] = useState<
    Outcome | undefined
  >();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);

  if (tracked !== model) {
    setTracked(model);
    if (tracked?.id !== model?.id) {
      setClosing(false);
      setError(undefined);
    }
    setHold(model?.hold);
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

  async function handleUndo() {
    const version = currentModel.decisionVersions.answer;
    if (!activeHold || busy || version === undefined) return;
    setBusy(true);
    setError(undefined);
    const result = await networkResult(
      () =>
        answerRequestAction({
          ...currentModel.writeTarget,
          undo: true,
          version,
          idempotencyKey: newIdempotencyKey(),
        }),
      requestUnavailable,
    );
    setBusy(false);
    if (!result.ok) {
      setError(result.detail ?? requestUnavailable);
      if (refreshErrorCodes.has(result.code)) {
        setHold(undefined);
        router.refresh();
      }
      return;
    }
    setHold(undefined);
    setOptimisticOutcome(undefined);
    router.refresh();
  }

  async function handleDecision(
    verb: string,
    answer: string,
    _pointer?: boolean,
    details?: DecisionDetails,
  ) {
    if (busy || !currentModel.allowedVerbs.includes(verb)) return;

    if (verb === "Answered") {
      const version = currentModel.decisionVersions.answer;
      if (version === undefined) return;
      setBusy(true);
      setError(undefined);
      const pickedOptionId = details?.pickedOptionId;
      const result = await networkResult(
        () =>
          answerRequestAction({
            ...currentModel.writeTarget,
            ...(pickedOptionId !== undefined
              ? { option: pickedOptionId }
              : { text: answer }),
            version,
            idempotencyKey: newIdempotencyKey(),
          }),
        requestUnavailable,
      );
      setBusy(false);
      if (!result.ok) {
        setError(result.detail ?? requestUnavailable);
        if (refreshErrorCodes.has(result.code)) {
          router.refresh();
        }
        return;
      }
      if (pickedOptionId !== undefined) {
        const nextHold = holdFromResult(result.value);
        if (nextHold) {
          setHold(nextHold);
          setOptimisticOutcome({
            verb: "Answered",
            answer: nextHold.optionLabel,
          });
          return;
        }
      }
      setOptimisticOutcome({ verb: "Answered", answer });
      router.refresh();
      return;
    }

    if (verb === "Approved" || verb === "Declined") {
      const operation =
        verb === "Approved" ? "approve_request" : "decline_request";
      const declineReason =
        verb === "Declined" ? details?.reason?.trim() : undefined;
      const version =
        verb === "Approved"
          ? currentModel.decisionVersions.approve
          : currentModel.decisionVersions.decline;
      if (version === undefined) return;
      setBusy(true);
      setError(undefined);
      const result = await networkResult(
        () =>
          decideApprovalAction({
            ...currentModel.writeTarget,
            operation,
            reason: declineReason || undefined,
            version,
            idempotencyKey: newIdempotencyKey(),
          }),
        requestUnavailable,
      );
      setBusy(false);
      if (!result.ok) {
        setError(result.detail ?? requestUnavailable);
        if (refreshErrorCodes.has(result.code)) {
          router.refresh();
        }
        return;
      }
      setOptimisticOutcome({
        verb,
        answer: currentModel.request.question,
        message: declineReason || undefined,
      });
      router.refresh();
    }
  }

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
      onUndo={activeHold ? () => void handleUndo() : undefined}
      onDecision={(verb, answer, pointer, details) =>
        void handleDecision(verb, answer, pointer, details)
      }
      isDecisionAllowed={(verb) =>
        currentModel.status === "pending" &&
        !activeHold &&
        !optimisticOutcome &&
        currentModel.allowedVerbs.includes(verb)
      }
      actionsSuspended={busy}
      navigation={{ ...navigation, onNavigate }}
      phone={phone}
      error={error}
      back={back}
    />
  );
}
