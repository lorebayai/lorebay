import { z } from "zod";

import { vendor } from "./decision-review";
import { endpoint } from "./endpoint";

const named = z.object({
  id: z.string(),
  name: z.string().nullable(),
});

const agent = named.extend({ vendor: vendor.optional() });

const person = named.extend({ former: z.boolean().optional() });

const auditActor = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("person"), person }),
  z.object({ kind: z.literal("agent"), agent, sponsor: person }),
  z.object({ kind: z.literal("token"), person, token: named }),
  z.object({ kind: z.literal("lorebay") }),
  z.object({
    kind: z.literal("operator"),
    name: z.string(),
    reason: z.string(),
  }),
]);

const auditTarget = z.object({
  kind: z.string(),
  id: z.string(),
  key: z.string().nullish(),
  name: z.string().nullish(),
  former: z.boolean().optional(),
  short_link: z.string().nullish(),
  vendor: vendor.optional(),
});

const auditSpace = z.object({
  id: z.string(),
  slug: z.string().nullish(),
  name: z.string().nullish(),
});

const auditItem = z.object({
  event_id: z.string(),
  occurred_at: z.string(),
  kind: z.string(),
  actor: auditActor,
  target: auditTarget.nullable(),
  space: auditSpace.nullable(),
});

const auditHidden = z.object({
  events: z.number().int().nonnegative(),
  private_spaces: z.number().int().nonnegative(),
});

export type AuditItem = z.output<typeof auditItem>;
export type AuditHiddenCounts = z.output<typeof auditHidden>;

const auditFilterInput = z.object({
  namespace: z.string(),
  person: z.string().optional(),
  kind: z.array(z.string()).optional(),
  actor: z.enum(["people", "agents"]).optional(),
  from: z.string().optional(),
  to: z.string().optional(),
});

export const listAuditEvents = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/audit-events",
  input: auditFilterInput.extend({
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(auditItem),
    next_cursor: z.string().nullable(),
    hidden: auditHidden.optional(),
  }),
  surface: "audit_log",
  caller: "web_session",
});

export const exportAuditEvents = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/audit-events",
  input: auditFilterInput,
  answer: z.never(),
  surface: "audit_log",
  caller: "web_session",
  accept: "text/csv",
});
