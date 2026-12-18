import { z } from "zod";

import { endpoint } from "./endpoint";

const listedAgent = z.object({
  id: z.string(),
  name: z.string(),
  sponsor: z.string(),
  vendor: z.object({
    code: z.string().nullable(),
    name: z.string(),
  }),
  disconnected: z.unknown().nullable(),
});

export type ListedAgent = z.output<typeof listedAgent>;

export const listAgents = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/agents",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    all: z.boolean().optional(),
  }),
  answer: z.object({
    items: z.array(listedAgent),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
});
