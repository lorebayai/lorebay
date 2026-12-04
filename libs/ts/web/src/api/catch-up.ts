import { z } from "zod";

import type { Endpoint } from "./endpoint";

const scope = z.object({
  namespace: z.string(),
  switcher: z
    .array(z.string())
    .max(100)
    .readonly()
    .transform((ids) => (ids.length ? ids.join(",") : undefined))
    .optional(),
});

export const watchChanges = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/changes",
  input: scope,
  answer: z.never(),
  surface: "live",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const watchSpaceChanges = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/changes",
  input: scope.extend({ space: z.string(), live_view: z.string().optional() }),
  answer: z.never(),
  surface: "live",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
