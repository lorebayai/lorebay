import { z } from "zod";

import { endpoint, type Endpoint } from "./endpoint";
import { spaceRole } from "./space-members";

export const spaceVisibility = z.enum(["open", "private"]);
const discoveryCounts = z.strictObject({
  people: z.number().int().nonnegative(),
  agents: z.number().int().nonnegative(),
});
const memberCounts = z.object({
  ...discoveryCounts.shape,
  by_role: z.object({
    owner: z.number().int().nonnegative(),
    admin: z.number().int().nonnegative(),
    contributor: z.number().int().nonnegative(),
    viewer: z.number().int().nonnegative(),
  }),
  tasks: z.number().int().nonnegative(),
  knowledge: z.number().int().nonnegative(),
  files: z.number().int().nonnegative(),
});
const memberPreview = z.array(z.object({ id: z.string(), name: z.string() }));
export const foundSpace = z.strictObject({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
  visibility: spaceVisibility,
});
export const openSpace = foundSpace.extend({
  visibility: z.literal("open"),
  about: z.string().nullable(),
  counts: discoveryCounts,
  member_preview: memberPreview,
});
export const memberSpace = z.object({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
  role: spaceRole,
  visibility: spaceVisibility.nullable(),
  about: z.string().nullable(),
  joined_at: z.string().nullish(),
  archived_at: z.iso.datetime({ offset: true }).nullish(),
  archived_by: z.string().nullish(),
  held: z.boolean().optional(),
  counts: memberCounts,
  member_preview: memberPreview,
});

export const listSpaces = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    view: z.literal("archived").optional(),
    q: z.string().optional(),
    visibility: spaceVisibility.optional(),
  }),
  answer: z.object({
    items: z.array(z.union([memberSpace, openSpace, foundSpace])),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type ListedSpace = z.output<typeof listSpaces.answer>["items"][number];
export type MemberSpace = z.output<typeof memberSpace>;

export function isMemberSpace(space: ListedSpace): space is MemberSpace {
  return "role" in space;
}

export const createSpace = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces",
  input: z.object({
    namespace: z.string(),
    name: z.string(),
    slug: z.string(),
    visibility: spaceVisibility.optional(),
  }),
  answer: z.object({
    id: z.string(),
    slug: z.string(),
    name: z.string(),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const joinSpace = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/join",
  input: z.strictObject({ namespace: z.string(), space: z.uuid() }),
  answer: z.object({
    outcome: z.literal("done"),
    type: z.literal("human"),
    username: z.string(),
    name: z.string(),
    role: spaceRole,
  }),
  surface: "web_api",
  caller: "web_session",
});
