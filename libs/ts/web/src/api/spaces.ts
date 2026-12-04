import { z } from "zod";

import type { Endpoint } from "./endpoint";

const role = z.enum(["owner", "admin", "contributor", "viewer"]);

export const listSpaces = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z
      .array(
        z.object({
          id: z.string(),
          slug: z.string(),
          name: z.string(),
          role: role.nullish(),
        }),
      )
      .transform((items) =>
        items.flatMap(({ id, slug, name, role }) =>
          role == null ? [] : [{ id, slug, name, role }],
        ),
      ),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
