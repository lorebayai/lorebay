import { z } from "zod";

import type { Endpoint } from "./endpoint";

const timestamp = z.iso.datetime({ offset: true });
const count = z.int().nonnegative();

export const agentStatus = z.enum([
  "waiting_on_you",
  "failed",
  "quiet",
  "waiting_on",
  "blocked",
  "working",
  "idle",
]);
export type AgentStatusCode = z.output<typeof agentStatus>;

export const agentConnection = z.enum([
  "connected",
  "disconnected",
  "needs_sign_in",
  "reads_only",
  "unused",
  "waiting_for_ok",
]);
export type AgentConnectionCode = z.output<typeof agentConnection>;

export const agentSort = z.enum(["attention", "name"]);
export type AgentSortCode = z.output<typeof agentSort>;

export const agentVendors = [
  { code: "claude", name: "Claude" },
  { code: "codex", name: "Codex" },
  { code: "cursor", name: "Cursor" },
  { code: "copilot-cli", name: "Copilot CLI" },
  { code: "gemini-cli", name: "Gemini CLI" },
  { code: "antigravity", name: "Antigravity" },
  { code: "chatgpt", name: "ChatGPT" },
  { code: "devin", name: "Devin" },
] as const;

export const agentVendorCode = z.enum([
  "claude",
  "codex",
  "cursor",
  "copilot-cli",
  "gemini-cli",
  "antigravity",
  "chatgpt",
  "devin",
]);
export type AgentVendorCode = z.output<typeof agentVendorCode>;

const ending = z.object({
  at: timestamp,
  reason: z.string(),
  actor: z.string().nullable(),
});

const agentSpace = z.object({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
  role: z.enum(["contributor", "viewer"]),
});

const agentCurrentTask = z.object({
  task_id: z.string(),
  key: z.string(),
  title: z.string(),
  short_link: z.string().nullable().optional(),
  space: z.object({
    id: z.string(),
    slug: z.string(),
    name: z.string(),
  }),
});

const agentFinishedTask = agentCurrentTask.extend({
  ended_at: timestamp,
});
export type AgentFinishedTask = z.output<typeof agentFinishedTask>;

const agentVendor = z.object({
  code: z.string().nullable(),
  name: z.string(),
  strength: z.string().nullable().optional(),
});

const carriedAgent = z.object({
  id: z.string(),
  name: z.string(),
  ended_at: timestamp.nullable(),
});

const agentSignIn = z.object({
  id: z.string(),
  sponsor: z.string(),
  client_id: z.string(),
  tool: z.object({
    name: z.string(),
    reported_name: z.string().optional(),
    software_id: z.string().nullable(),
    version: z.string().nullable(),
  }),
  vendor: z.object({
    code: z.string().nullable(),
    name: z.string(),
    strength: z.string(),
  }),
  posts: z.boolean(),
  posts_set_by: z.string().nullable(),
  receives_personal_context: z.boolean().optional(),
  plugin_request: z.string().optional(),
  agents: z.array(carriedAgent),
  created_at: timestamp,
  first_used_at: timestamp.nullable(),
  last_used_at: timestamp.nullable(),
  state: z.enum(["live", "unused", "disconnected"]),
  ending: ending.nullable(),
});
export type AgentSignIn = z.output<typeof agentSignIn>;

export const listSignIns = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/sign-ins",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(agentSignIn),
    next_cursor: z.string().nullish(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const listedAgent = z.object({
  id: z.string(),
  name: z.string(),
  state: z.string(),
  status: agentStatus,
  status_task: agentCurrentTask.optional(),
  last_write_at: timestamp.optional(),
  waiting_on: z.string().optional(),
  waiting_on_name: z.string().optional(),
  connection: agentConnection,
  disconnected: ending.nullable(),
  sponsor: z.string(),
  sponsor_name: z.string().optional(),
  last_used_at: timestamp.optional(),
  vendor: agentVendor,
  spaces: z.array(agentSpace),
  private_spaces: count,
  current_task: agentCurrentTask.nullable(),
  finished_tasks: z.array(agentFinishedTask).default([]),
  last_task_at: timestamp.nullable(),
  joined_at: timestamp,
  awaiting_first_space: z.boolean(),
  refusal: z.string().nullable(),
  refusal_code: z.string().optional(),
  refusal_values: z.record(z.string(), z.unknown()).optional(),
  sign_ins: z.array(agentSignIn),
});
export type ListedAgent = z.output<typeof listedAgent>;

export const agentCounts = z.object({
  status: z.object({
    waiting_on_you: count,
    failed: count,
    quiet: count,
    waiting_on: count,
    blocked: count,
    working: count,
    idle: count,
  }),
  vendor: z.record(z.string(), count),
  sponsor: z.record(z.string(), count).optional(),
});
export type AgentCounts = z.output<typeof agentCounts>;

const resolvedAgentRequest = z.object({
  id: z.string(),
  key: z.string().nullable(),
  short_link: z.string().nullable(),
  kind: z.string(),
  verb: z.string(),
  space: z.object({ id: z.string(), slug: z.string() }).nullable(),
  state: z.string(),
  asker: z.discriminatedUnion("kind", [
    z.object({
      kind: z.literal("agent"),
      id: z.string(),
      name: z.string(),
      sponsor: z.object({ id: z.string(), name: z.string() }),
    }),
    z.object({
      kind: z.literal("person"),
      id: z.string(),
      name: z.string(),
    }),
  ]),
  target: z
    .object({
      kind: z.string(),
      id: z.string(),
      key: z.string().nullable(),
      title: z.string(),
      version: z.int(),
    })
    .nullable(),
  resolution: z.object({
    by: z.object({ id: z.string(), name: z.string() }).nullable().optional(),
    resolved_at: timestamp,
    channel: z.string(),
    decision: z.string(),
    outcome: z.string(),
    version: z.int(),
  }),
});
export type ResolvedAgentRequest = z.output<typeof resolvedAgentRequest>;

const agentListPage = z.object({
  items: z.array(listedAgent),
  counts: agentCounts.optional(),
  total: count.optional(),
  next_cursor: z.string().nullable(),
  resolved_requests: z
    .object({
      items: z.array(resolvedAgentRequest),
      next_cursor: z.string().nullable(),
      private_spaces: count.optional(),
    })
    .optional(),
});
export type AgentListPage = z.output<typeof agentListPage>;

export const listAgents = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/agents",
  input: z.object({
    namespace: z.string().min(1),
    all: z.boolean().optional(),
    sponsor: z.string().optional(),
    status: z.array(agentStatus).optional(),
    connection: z.array(agentConnection).optional(),
    vendor: z.array(agentVendorCode).optional(),
    space: z.array(z.string().min(1)).optional(),
    q: z.string().optional(),
    sort: agentSort.optional(),
    limit: z.int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    resolved_requests_cursor: z.string().optional(),
  }),
  answer: agentListPage,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const agentEffectKey = z.object({
  space_id: z.string(),
  key: z.string(),
});

const agentEffects = z.object({
  spaces: count,
  working_tasks: count,
  planned_assignments: count,
  requests: count,
  released_goals: count,
  canceled_task_keys: z.array(agentEffectKey),
  returned_task_keys: z.array(agentEffectKey),
  withdrawn_request_keys: z.array(agentEffectKey),
  released_goal_keys: z.array(agentEffectKey),
});
export type AgentEffects = z.output<typeof agentEffects>;

export const agentWaitingRequest = z.object({
  id: z.string(),
  key: z.string(),
  kind: z.string(),
  short_link: z.string().nullable(),
});
export type AgentWaitingRequest = z.output<typeof agentWaitingRequest>;

export const agentDetail = listedAgent.extend({
  waiting: z.array(agentWaitingRequest),
});
export type AgentDetail = z.output<typeof agentDetail>;

const disconnectedAgentResponse = z.object({
  outcome: z.enum(["preview", "done"]),
  agent: agentDetail,
  connections: z.array(z.string()),
  effects: agentEffects.nullable(),
});
export type DisconnectedAgentResponse = z.output<
  typeof disconnectedAgentResponse
>;

export const disconnectAgent = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/agents/{agent}/disconnect",
  input: z.object({
    namespace: z.string().min(1),
    agent: z.string().min(1),
    confirm: z.boolean(),
    sponsor: z.string().optional(),
  }),
  answer: disconnectedAgentResponse,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const removeAgentFromSpace = {
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}",
  input: z.object({
    namespace: z.string().min(1),
    space: z.string().min(1),
    agent: z.string().min(1),
    confirm: z.boolean(),
    /** Set to remove another person's agent without leading the space. */
    sponsor: z.string().optional(),
  }),
  answer: z.object({
    outcome: z.enum(["preview", "done"]),
    effects: agentEffects,
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getAgent = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/agents/{agent}",
  input: z.object({
    namespace: z.string().min(1),
    agent: z.string().min(1),
    sponsor: z.string().optional(),
  }),
  answer: agentDetail,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const agentPromptKind = z.enum(["stop", "follow_up", "retry", "rename"]);
export type AgentPromptKind = z.output<typeof agentPromptKind>;

export const agentPromptResponse = z.object({
  kind: agentPromptKind,
  prompt: z.string(),
});
export type AgentPromptResponse = z.output<typeof agentPromptResponse>;

export const getAgentPrompt = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/agents/{agent}/prompt",
  input: z.object({
    namespace: z.string().min(1),
    agent: z.string().min(1),
    kind: agentPromptKind,
    task: z.string().optional(),
    name: z.string().optional(),
  }),
  answer: agentPromptResponse,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const namedAgent = z.object({
  id: z.string(),
  name: z.string(),
});

const agentControlResponse = z.object({
  outcome: z.enum(["preview", "done"]),
  agents: z.array(namedAgent),
  connections: z.array(z.string()),
  effects: agentEffects.nullable(),
});
export type AgentControlResponse = z.output<typeof agentControlResponse>;

export const disconnectSignIn = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect",
  input: z.object({
    namespace: z.string().min(1),
    sign_in: z.string().min(1),
    confirm: z.boolean(),
  }),
  answer: agentControlResponse,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
