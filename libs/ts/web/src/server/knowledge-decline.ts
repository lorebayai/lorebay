import "server-only";

import type { WebMessageKey } from "../../messages";
import type { KnowledgeDeclineReason } from "../api/knowledge";
import { readKnowledge } from "../api/knowledge";
import { call, WebApiError } from "./caller";

const declineReasonMap: Record<
  "duplicate" | "untrue" | "place" | "unneeded",
  KnowledgeDeclineReason
> = {
  duplicate: "duplicate",
  untrue: "not_true",
  place: "wrong_place",
  unneeded: "not_needed",
};

export const invalidDuplicateKey =
  "web.knowledge.refusal.invalidDuplicate" as const satisfies WebMessageKey;

export class InvalidDuplicateError extends WebApiError {
  readonly messageKey = invalidDuplicateKey;

  constructor() {
    super(
      422,
      "validation.failed",
      "problem",
      "Enter another entry’s key or path in this space.",
    );
  }
}

export async function resolveKnowledgeDecline({
  namespace,
  space,
  selectedId,
  text,
}: {
  namespace: string;
  space: string;
  selectedId: string | null;
  text?: string;
}): Promise<{
  reason?: KnowledgeDeclineReason;
  duplicate_of?: string;
  text?: string;
}> {
  const reason =
    selectedId && selectedId in declineReasonMap
      ? declineReasonMap[selectedId as keyof typeof declineReasonMap]
      : undefined;
  let duplicate_of: string | undefined;
  if (reason === "duplicate") {
    const ref = text?.trim() ?? "";
    if (!ref) throw new InvalidDuplicateError();
    try {
      duplicate_of = (
        await call(readKnowledge, { namespace, space, entry: ref })
      ).id;
    } catch (error) {
      if (error instanceof WebApiError && error.code === "not_found.generic")
        throw new InvalidDuplicateError();
      throw error;
    }
  }
  const note = reason !== "duplicate" && text?.trim() ? text.trim() : undefined;
  return { reason, duplicate_of, text: note };
}
