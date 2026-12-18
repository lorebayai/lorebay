import { z } from "zod";

import { endpoint } from "./endpoint";

const scope = z.object({ namespace: z.string(), space: z.string() });
const memberScope = scope.extend({ member: z.string() });

export const spaceRole = z.enum(["owner", "admin", "contributor", "viewer"]);
export type SpaceMemberRole = z.infer<typeof spaceRole>;

const writeOutcome = z.enum(["done", "partly_done", "waiting"]);
const timestamp = z.string();

const formerSpan = z.object({
  joined_at: timestamp,
  left_at: timestamp,
});

export const spaceMemberAgent = z.object({
  kind: z.string(),
  agent: z.object({
    id: z.string(),
    name: z.string(),
  }),
  role: spaceRole,
  state: z.enum(["active", "pending"]).optional(),
  joined_at: timestamp.nullable(),
  former: formerSpan.optional(),
});

export type SpaceMemberAgent = z.infer<typeof spaceMemberAgent>;

export const spaceMemberGroup = z.object({
  kind: z.string(),
  person: z.object({
    id: z.string(),
    username: z.string(),
    name: z.string(),
  }),
  role: spaceRole,
  joined_at: timestamp,
  former: formerSpan.optional(),
  agents: z.array(spaceMemberAgent),
});

export type SpaceMemberGroup = z.infer<typeof spaceMemberGroup>;

const roleCounts = z.object({
  owner: z.number().int().nonnegative(),
  admin: z.number().int().nonnegative(),
  contributor: z.number().int().nonnegative(),
  viewer: z.number().int().nonnegative(),
});

export const spaceMembersPage = z.object({
  items: z.array(spaceMemberGroup),
  counts: z.object({
    people: z.number().int().nonnegative(),
    agents: z.number().int().nonnegative(),
    by_role: roleCounts,
  }),
  next_cursor: z.string().nullable(),
});

export type SpaceMembersPage = z.infer<typeof spaceMembersPage>;

const memberWriteAnswer = z.object({
  outcome: writeOutcome,
  type: z.enum(["human", "agent"]),
  username: z.string(),
  name: z.string(),
  role: spaceRole,
  agent_name: z.string().optional(),
  agent_id: z.string().optional(),
});

export type SpaceMemberWrite = z.infer<typeof memberWriteAnswer>;

/** Lists current or former people in a space with their agents under each person. */
export const listMembers = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/members",
  input: scope.extend({
    limit: z.literal(100),
    cursor: z.string().optional(),
    former: z.boolean().optional(),
  }),
  answer: spaceMembersPage,
  surface: "web_api",
  caller: "web_session",
});

/** Adds an org person to a space with a starting role. */
export const addMember = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/members",
  input: scope.extend({
    person: z.string(),
    role: spaceRole,
  }),
  answer: memberWriteAnswer,
  surface: "web_api",
  caller: "web_session",
});

/** Changes a current member's role in a space. */
export const changeMember = endpoint({
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
  input: memberScope.extend({
    role: spaceRole,
  }),
  answer: memberWriteAnswer,
  surface: "web_api",
  caller: "web_session",
});

/** Previews or confirms removing a member from a space. */
export const removeMember = endpoint({
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
  input: memberScope.extend({
    confirm: z.boolean(),
  }),
  answer: z.object({
    outcome: writeOutcome,
  }),
  surface: "web_api",
  caller: "web_session",
});
