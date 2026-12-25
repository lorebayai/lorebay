import { getTranslations } from "next-intl/server";
import "server-only";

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

async function invalidDuplicate(): Promise<never> {
  const t = await getTranslations();
  throw new WebApiError(
    422,
    "validation.failed",
    "problem",
    t("web.knowledge.refusal.invalidDuplicate"),
  );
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
    if (!ref) return invalidDuplicate();
    try {
      duplicate_of = (
        await call(readKnowledge, { namespace, space, entry: ref })
      ).id;
    } catch (error) {
      if (error instanceof WebApiError && error.code === "not_found.generic")
        return invalidDuplicate();
      throw error;
    }
  }
  const note = reason !== "duplicate" && text?.trim() ? text.trim() : undefined;
  return { reason, duplicate_of, text: note };
}
