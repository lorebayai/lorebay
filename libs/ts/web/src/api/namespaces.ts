import { z } from "zod";

import type { Endpoint } from "./endpoint";

const namespace = z.object({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
  kind: z.enum(["org", "personal"]),
  person_name: z.string().optional(),
});

export const listNamespaces = {
  method: "GET",
  path: "/v1/namespaces",
  input: z.object({
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(
      namespace.extend({ waiting: z.number().int().nonnegative() }),
    ),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getNamespace = {
  method: "GET",
  path: "/v1/namespaces/{namespace}",
  input: z.object({ namespace: z.string() }),
  answer: namespace.extend({
    permissions: z.array(z.string()),
    person_id: z.string().optional(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
