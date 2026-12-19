import { z } from "zod";

import type { Endpoint } from "./endpoint";

const time = z.iso.datetime({ precision: 3 });
const scope = z.object({
  namespace: z.string(),
  space: z.string(),
});
const outcome = z.literal("done");
const repeat = z.object({ outcome, replayed: z.literal(true) });

const vendor = z.object({
  code: z.string().optional(),
  name: z.string(),
});
const agentWriter = z.object({
  kind: z.literal("agent"),
  id: z.string(),
  name: z.string(),
  sponsor_id: z.string(),
  vendor,
});
const personWriter = z.object({
  kind: z.literal("person"),
  id: z.string(),
  name: z.string(),
});
const writer = z.discriminatedUnion("kind", [agentWriter, personWriter]);
const person = z.object({ id: z.string(), name: z.string() });

const proposal = z.object({
  id: z.string(),
  revision: z.string(),
  text: z.string(),
  writer: agentWriter,
  created_at: time,
});

export const personalContextRemoved = z.object({
  field: z.enum(["text", "summary"]),
  kind: z.enum(["secret", "hidden"]),
  count: z.number().int().nonnegative(),
  line: z.number().int().nonnegative(),
});

export const personalContextDocument = z.object({
  revision: z.string(),
  text: z.string().nullable(),
  writer: writer.nullable(),
  approved_by: person.nullable(),
  updated_at: time.nullable(),
  disclosure: z.string(),
  proposals: z.array(proposal).optional(),
});

export const deletePreview = z.object({
  space: z.string(),
  effect: z.string(),
});

export const sharePreview = z.object({
  name: z.string(),
  path: z.string(),
  summary: z.string(),
  body: z.string(),
  audience: z.string(),
  removed: z.array(personalContextRemoved),
});

const setResponse = z.object({
  outcome,
  revision: z.string(),
  changed: z.boolean(),
  writer,
  approved_by: person.nullable(),
  updated_at: time,
  removed: z.array(personalContextRemoved),
});
const deleteResponse = z.object({ outcome, revision: z.string() });
const approveResponse = z.object({
  outcome,
  revision: z.string(),
  writer,
  approved_by: person,
  updated_at: time,
});
const declineResponse = z.object({ outcome, revision: z.string() });
const submitted = z.object({
  outcome,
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

export const getPersonalContext = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
  input: scope,
  answer: personalContextDocument,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const setPersonalContext = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
  input: scope.extend({
    revision: z.string(),
    text: z.string(),
    proposal_id: z.string().optional(),
  }),
  answer: z.union([setResponse, repeat]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const deletePersonalContext = {
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
  input: scope.extend({
    revision: z.string(),
    confirm: z.boolean(),
  }),
  answer: z.union([deleteResponse, repeat]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const approvePersonalContextProposal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve",
  input: scope.extend({
    proposal: z.string(),
    revision: z.string(),
  }),
  answer: z.union([approveResponse, repeat]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const declinePersonalContextProposal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline",
  input: scope.extend({
    proposal: z.string(),
    revision: z.string(),
  }),
  answer: z.union([declineResponse, repeat]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const proposeKnowledgeFromPersonalContext = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/personal-context/propose",
  input: scope.extend({
    revision: z.string(),
    first_line: z.number().int().positive(),
    last_line: z.number().int().positive(),
    path: z.string(),
    summary: z.string(),
    confirm: z.boolean(),
  }),
  answer: z.union([submitted, repeat]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type PersonalContextApiDocument = z.output<
  typeof personalContextDocument
>;
