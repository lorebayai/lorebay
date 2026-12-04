import { z } from "zod";

import type { Endpoint } from "./endpoint";

export const listRequests = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/requests",
  input: z.object({
    namespace: z.string(),
    view: z.literal("waiting").optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    counts: z.record(z.string(), z.number().int().nonnegative()),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
