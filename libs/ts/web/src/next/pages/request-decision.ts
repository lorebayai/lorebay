import type { Translate } from "@lorebay/ui/messages";
import type {
  ClosedQuestion,
  ClosedQuestionReason,
  DecisionDetails,
  Outcome,
} from "../../views/spaces/requests/request";
import {
  approveProposalAction,
  declineProposalAction,
} from "../actions/knowledge";
import { answerRequestAction, decideApprovalAction } from "../actions/request";
import type {
  FocusedRequestHold,
  FocusedRequestModel,
  RequestWriteTarget,
} from "./request-projection";

export function requestUnavailable(t: Translate) {
  return t("web.requests.decision.unavailable", { brand: t("brand") });
}

export const refreshErrorCodes = new Set([
  "goal.version_changed",
  "request.version_changed",
  "request.preview_changed",
  "request.already_decided",
  "request.already_withdrawn",
  "request.already_stale",
  "request.held_changed",
  "request.words_removed",
  "access.forbidden",
  "access.role_not_allowed",
  "request.not_decider",
  "not_found.generic",
]);

export function closedQuestionReason(
  code: string,
): ClosedQuestionReason | undefined {
  if (code === "request.already_withdrawn") return "withdrawn";
  if (code === "request.already_stale") return "stale";
  if (
    code === "request.already_decided" ||
    code === "request.already_resolved" ||
    code === "request.already_approved" ||
    code === "request.already_rejected"
  )
    return "decided";
  if (
    code === "access.denied" ||
    code === "access.forbidden" ||
    code === "access.role_not_allowed" ||
    code === "request.not_decider" ||
    code.startsWith("not_found.")
  )
    return "no-access";
  return undefined;
}

export function closedCardFor(
  id: string,
  reason: ClosedQuestionReason,
  asker?: string,
): ClosedQuestion & { id: string } {
  return {
    id,
    reason,
    asker:
      reason === "no-access" || reason === "stale"
        ? undefined
        : asker || undefined,
  };
}

export type ClientHold = {
  id: string;
  optionId: string;
  optionLabel: string;
  until: number;
};

export function holdDelay(until: number) {
  return Math.max(0, until - Date.now()) + 150;
}

export function clientHold(
  hold: FocusedRequestHold | undefined,
): ClientHold | undefined {
  if (!hold) return undefined;
  return {
    id: hold.id,
    optionId: hold.optionId,
    optionLabel: hold.optionLabel,
    until: Date.now() + hold.remainingMs,
  };
}

export function clientNotMeHold(
  hold: { id: string; decisionId: string; remainingMs: number } | undefined,
): { id: string; decisionId: string; until: number } | undefined {
  if (!hold) return undefined;
  return {
    id: hold.id,
    decisionId: hold.decisionId,
    until: Date.now() + hold.remainingMs,
  };
}

export function holdOutcome(
  hold: Pick<ClientHold, "optionLabel"> | undefined,
  outcome: Outcome | undefined,
): Outcome | undefined {
  return hold ? { verb: "Answered", answer: hold.optionLabel } : outcome;
}

export type WriteIntent =
  | { kind: "undo"; version: number; held?: string }
  | { kind: "option"; optionId: string; label: string; version: number }
  | { kind: "text"; text: string; version: number; held?: string }
  | { kind: "approve"; version: number; preview?: string }
  | {
      kind: "decline";
      reason?: string;
      version: number;
      dismiss?: true;
      held?: string;
      onRecorded?: () => void;
    }
  | { kind: "approve_knowledge"; proposal: string; hash: string }
  | {
      kind: "decline_knowledge";
      proposal: string;
      hash: string;
      selectedId: string | null;
      text?: string;
      onRecorded?: () => void;
    };

export function holdFromResult(result: unknown): ClientHold | undefined {
  if (typeof result !== "object" || result === null || !("hold" in result))
    return undefined;
  const hold = (
    result as {
      hold?:
        | {
            id?: string;
            kind: string;
            state: string;
            option?: { id: string; label: string };
            deadline?: string;
            server_time?: string;
          }
        | null
        | undefined;
    }
  ).hold;
  if (
    !hold ||
    typeof hold.id !== "string" ||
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
    id: hold.id,
    optionId: hold.option.id,
    optionLabel: hold.option.label,
    until: Date.now() + remaining,
  };
}

/** State of a returned pick hold when the reply includes one. */
export function pickHoldState(
  value: unknown,
): "held" | "settled" | "taken_back" | "beaten" | undefined {
  if (typeof value !== "object" || value === null || !("hold" in value)) {
    return undefined;
  }
  const hold = (value as { hold?: { kind?: string; state?: string } | null })
    .hold;
  if (!hold || hold.kind !== "pick") return undefined;
  return hold.state === "held" ||
    hold.state === "settled" ||
    hold.state === "taken_back" ||
    hold.state === "beaten"
    ? hold.state
    : undefined;
}

export function decisionIntent(
  model: FocusedRequestModel,
  verb: string,
  answer: string,
  details?: DecisionDetails,
  held?: string,
): WriteIntent | undefined {
  if (!model.allowedVerbs.includes(verb)) return undefined;

  if (verb === "Answered") {
    const version = model.decisionVersions.answer;
    if (version === undefined) return undefined;
    const pickedOptionId = details?.pickedOptionId;
    if (pickedOptionId !== undefined) {
      return {
        kind: "option",
        optionId: pickedOptionId,
        label: answer,
        version,
      };
    }
    return {
      kind: "text",
      text: answer,
      version,
      ...(held !== undefined && { held }),
    };
  }

  if (verb === "Approved" || verb === "Declined" || verb === "Dismissed") {
    const declineReason =
      verb === "Declined" || verb === "Dismissed"
        ? details?.reason?.trim()
        : undefined;
    const version =
      verb === "Approved"
        ? model.decisionVersions.approve
        : model.decisionVersions.decline;
    if (version === undefined) return undefined;
    if (verb === "Approved") {
      const preview = model.decisionVersions.approvePreview;
      return { kind: "approve", version, preview };
    }
    return {
      kind: "decline",
      reason: declineReason || undefined,
      version,
      ...(verb === "Dismissed" ? { dismiss: true as const } : {}),
      onRecorded: details?.onRecorded,
      ...(held !== undefined && { held }),
    };
  }
  return undefined;
}

export function undoIntent(
  model: Pick<FocusedRequestModel, "decisionVersions">,
  held?: string,
): { kind: "undo"; version: number; held?: string } | undefined {
  const version = model.decisionVersions.answer;
  return version === undefined
    ? undefined
    : { kind: "undo", version, ...(held !== undefined && { held }) };
}

export async function sendDecision(
  writeTarget: RequestWriteTarget,
  intent: WriteIntent,
  idempotencyKey: string,
) {
  switch (intent.kind) {
    case "undo":
      return answerRequestAction({
        ...writeTarget,
        undo: true,
        ...(intent.held !== undefined && { held: intent.held }),
        version: intent.version,
        idempotencyKey,
      });
    case "option":
      return answerRequestAction({
        ...writeTarget,
        option: intent.optionId,
        version: intent.version,
        idempotencyKey,
      });
    case "text":
      return answerRequestAction({
        ...writeTarget,
        text: intent.text,
        ...(intent.held !== undefined && { held: intent.held }),
        version: intent.version,
        idempotencyKey,
      });
    case "approve":
      return decideApprovalAction({
        ...writeTarget,
        operation: "approve_request",
        version: intent.version,
        preview: intent.preview,
        idempotencyKey,
      });
    case "decline":
      return decideApprovalAction({
        ...writeTarget,
        operation: "decline_request",
        reason: intent.reason,
        ...(intent.held !== undefined && { held: intent.held }),
        version: intent.version,
        idempotencyKey,
      });
    case "approve_knowledge":
      return approveProposalAction({
        namespace: writeTarget.namespace,
        space: writeTarget.space ?? "",
        proposal: intent.proposal,
        hash: intent.hash,
        idempotencyKey,
      });
    case "decline_knowledge":
      return declineProposalAction({
        namespace: writeTarget.namespace,
        space: writeTarget.space ?? "",
        proposal: intent.proposal,
        hash: intent.hash,
        selectedId: intent.selectedId,
        text: intent.text,
        idempotencyKey,
      });
  }
}
