import { z } from "zod";

import type { WebApiError } from "../../server/caller";
import type { ConsentRefusalCause } from "../../views/agents/joining/consent-view";

const causes = [
  "address",
  "client_id_mismatch",
  "invalid_document",
  "redirect_uri_not_listed",
  "response",
  "too_large",
  "unreachable",
] as const satisfies readonly ConsentRefusalCause[];
const refusalMembers = z.object({
  cause: z.enum(causes).catch("invalid_document"),
  host: z.string().optional().catch(undefined),
});

export function appRefusal(error: WebApiError) {
  if (error.code === "sign_in.too_many_app_checks")
    return {
      cause: "limited" as const,
      retryMinutes: Math.ceil(Number(error.retryAfter) / 60) || undefined,
    };
  return error.code === "sign_in.app_refused"
    ? refusalMembers.parse(error.members ?? {})
    : undefined;
}

export type AppRefusal = NonNullable<ReturnType<typeof appRefusal>>;
