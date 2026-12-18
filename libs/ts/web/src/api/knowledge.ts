import { z } from "zod";

import type { Endpoint } from "./endpoint";

const time = z.iso.datetime({ precision: 3 });

const scope = z.object({
  namespace: z.string(),
  space: z.string(),
});

const paging = z.object({
  limit: z.number().int().min(1).max(100).optional(),
  cursor: z.string().optional(),
});

function page<Item extends z.ZodType>(item: Item) {
  return z.object({
    items: z.array(item),
    next_cursor: z.string().nullable(),
  });
}

const listItem = z.object({
  id: z.string().optional(),
  path: z.string(),
  name: z.string(),
  key: z.string().optional(),
  summary: z.string().optional(),
});

const versionKind = z.enum(["content", "deletion"]);

const knowledgeEntry = z.object({
  rule: z.boolean(),
  rule_notice: z.string().optional(),
  id: z.string(),
  key: z.string(),
  path: z.string(),
  name: z.string(),
  version: z.number().int().positive().nullable(),
  kind: versionKind.nullable(),
  state: z.enum(["proposed", "in_force"]),
  summary: z.string().nullable(),
  content: z.string().nullable(),
  applied_by: z.string().nullable(),
  applied_at: time.nullable(),
});

const historyVersion = z.object({
  rule: z.boolean(),
  version: z.number().int().positive(),
  kind: versionKind,
  applied_by: z.string(),
  applied_at: time,
  request_key: z.string().nullable(),
});

const submitted = z.object({
  outcome: z.literal("done"),
  requests: z
    .array(
      z.object({
        key: z.string().nullable(),
        proposal_ids: z.array(z.string()),
        removed: z.array(z.string()).default([]),
        say: z.string().optional(),
      }),
    )
    .min(1),
});

export const knowledgeWrite = z.union([
  submitted,
  knowledgeEntry.extend({
    outcome: z.literal("done"),
    removed: z.array(z.string()).default([]),
  }),
]);

export const listKnowledge = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
  input: scope.extend(paging.shape).extend({
    prefix: z.string().optional(),
    keyword: z.string().optional(),
  }),
  answer: page(listItem),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const readKnowledge = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}",
  input: scope.extend({
    entry: z.string(),
    r: z.number().int().positive().optional(),
  }),
  answer: knowledgeEntry,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const readKnowledgeHistory = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}/history",
  input: scope.extend(paging.shape).extend({
    entry: z.string(),
  }),
  answer: page(historyVersion),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const writeKnowledge = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
  input: scope.extend({
    path: z.string(),
    name: z.string().optional(),
    summary: z.string(),
    content: z.string(),
  }),
  answer: knowledgeWrite,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const editKnowledge = {
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}",
  input: scope.extend({
    entry: z.string(),
    version: z.number().int().positive(),
    name: z.string().nullable().optional(),
    summary: z.string().optional(),
    content: z.string().optional(),
  }),
  answer: knowledgeWrite,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type KnowledgeListItem = z.output<typeof listItem>;
export type KnowledgeEntry = z.output<typeof knowledgeEntry>;
export type KnowledgeVersionItem = z.output<typeof historyVersion>;
export type KnowledgeWriteResult = z.output<typeof knowledgeWrite>;
