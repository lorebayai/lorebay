import { z } from "zod";

import { endpoint } from "./endpoint";
import { spaceRole } from "./space-members";
import { spaceVisibility } from "./spaces";

const scope = z.object({ namespace: z.string(), space: z.string() });
const agentRole = z.enum(["contributor", "viewer"]);
export const joiningRole = spaceRole.exclude(["owner"]);
export type JoiningRole = z.infer<typeof joiningRole>;
export const spaceAdders = z.enum(["leads", "contributors"]);
export type SpaceAdders = z.infer<typeof spaceAdders>;
const writeOutcome = z.enum(["done", "partly_done", "waiting"]);

export const spaceAccessPatch = {
  visibility: spaceVisibility.optional(),
  joining_role: joiningRole.optional(),
  adders: spaceAdders.optional(),
};

export const spaceAccessRecord = {
  state: z.string().optional(),
  held: z.boolean().optional(),
  hold: z.object({ sentence: z.string() }).nullish(),
  archived_at: z.iso.datetime({ offset: true }).nullish(),
  archived_by: z.string().nullish(),
  settings: z
    .object({ joining_role: joiningRole, adders: spaceAdders.optional() })
    .optional(),
};

export type WritesClosed = "archived" | "held" | undefined;

export function writesClosed(space: {
  state?: string;
  held?: boolean;
}): WritesClosed {
  if (space.state === "archived") return "archived";
  return space.held ? "held" : undefined;
}

export const joinPromptToolCodes = [
  "claude-app",
  "claude-code",
  "codex",
  "cursor",
  "copilot-cli",
  "gemini-cli",
  "antigravity",
  "other",
] as const;

export const joinPromptTool = z.enum(joinPromptToolCodes);
export type JoinPromptTool = z.infer<typeof joinPromptTool>;

export const joinPromptAnswer = z.object({
  namespace: z.object({ id: z.string() }),
  space: z.object({
    id: z.string(),
    slug: z.string(),
    name: z.string(),
  }),
  join_code: z.string(),
  mcp_address: z.string(),
  prompt: z.string(),
  connect_message: z.string().nullable(),
  connect_step: z.string().nullable(),
  connect_note: z.string().optional(),
  connected_tool: z.string().nullable(),
  connected_tools: z.array(z.string()).optional(),
  last_named_tool: z.string().nullable(),
  plugin_request: z.string().nullable(),
  recent_plugin_request: z.string().nullable().optional(),
});

export type JoinPromptAnswer = z.infer<typeof joinPromptAnswer>;

export const changeSpace = endpoint({
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/spaces/{space}",
  input: scope.extend({
    name: z.string().optional(),
    about: z.string().nullable().optional(),
    slug: z.string().optional(),
    agent_ok: z.boolean().optional(),
    agent_role: agentRole.optional(),
    expected_name: z.string().optional(),
    ...spaceAccessPatch,
  }),
  answer: z.object({
    outcome: writeOutcome,
    id: z.string(),
    slug: z.string(),
    name: z.string(),
    role: spaceRole.nullish(),
    caller_person: z.string(),
    about: z.string().nullish(),
    agent_ok: z.boolean().optional(),
    agent_role: spaceRole.optional(),
    visibility: spaceVisibility.nullish(),
    ...spaceAccessRecord,
  }),
  surface: "web_api",
  caller: "web_session",
});

export type ChangeSpaceInput = z.input<typeof changeSpace.input>;
export type ChangedSpace = z.infer<typeof changeSpace.answer>;

export const archiveSpace = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/archive",
  input: scope.extend({
    confirm: z.boolean(),
    confirmation: z.string().optional(),
  }),
  answer: changeSpace.answer,
  surface: "web_api",
  caller: "web_session",
});

export const restoreSpace = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/restore",
  input: scope,
  answer: changeSpace.answer,
  surface: "web_api",
  caller: "web_session",
});

export const deleteSpace = endpoint({
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}",
  input: scope.extend({
    confirm: z.boolean(),
    name: z.string().optional(),
  }),
  answer: z.object({ outcome: z.literal("done") }),
  surface: "web_api",
  caller: "web_session",
});

export const getJoinPrompt = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/join-prompt",
  input: scope.extend({
    tool: joinPromptTool.optional(),
    connect_step: z.boolean().optional(),
    keep_tool: z.boolean().optional(),
  }),
  answer: joinPromptAnswer,
  surface: "web_api",
  caller: "web_session",
});

/** What connects one tool; a person with no space has no join code. */
export const toolConnectAnswer = z.object({
  mcp_address: z.string(),
  prompt: z.string().nullable(),
  connect_message: z.string().nullable(),
  connect_step: z.string().nullable(),
  connect_note: z.string().optional(),
  connected_tool: z.string().nullable(),
  connected_tools: z.array(z.string()).optional(),
  last_named_tool: z.string().nullable(),
  plugin_request: z.string().nullable(),
  recent_plugin_request: z.string().nullable().optional(),
  // A lookup names the one it answered for: the space, or the namespace where none was asked.
  namespace: z.object({ id: z.string() }).optional(),
  space: z.object({ id: z.string() }).optional(),
});
export type ToolConnectAnswer = z.output<typeof toolConnectAnswer>;

export const getAccountJoinPrompt = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/join-prompt",
  input: z.object({
    namespace: z.string().min(1),
    tool: joinPromptTool.optional(),
    connect_step: z.boolean().optional(),
    keep_tool: z.boolean().optional(),
  }),
  answer: toolConnectAnswer.extend({
    namespace: z.object({ id: z.string(), slug: z.string(), name: z.string() }),
    in_space: z.boolean(),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const rotateJoinCode = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/rotate-join-code",
  input: scope,
  answer: joinPromptAnswer.extend({
    outcome: writeOutcome,
  }),
  surface: "web_api",
  caller: "web_session",
});
