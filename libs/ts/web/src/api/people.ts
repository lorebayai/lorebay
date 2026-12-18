import { z } from "zod";

import { endpoint } from "./endpoint";

const role = z.enum(["admin", "member"]);
const timestamp = z.iso.datetime({ offset: true });

const person = z.object({
  id: z.string(),
  username: z.string(),
  name: z.string(),
  role: role.nullable(),
  added_at: timestamp,
  removed_at: timestamp.nullable(),
  left: z.boolean().nullable(),
  agents: z.number().int().nonnegative(),
});

export type Person = z.output<typeof person>;

export const listPeople = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/people",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    former: z.boolean().optional(),
    find: z.string().optional(),
    role: role.optional(),
    sort: z.enum(["name", "role"]).optional(),
    person_id: z.array(z.string()).optional(),
  }),
  answer: z.object({
    items: z.array(person),
    total: z.number().int().nonnegative(),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const changePerson = endpoint({
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/people/{person}",
  input: z.object({
    namespace: z.string(),
    person: z.string(),
    role,
  }),
  answer: z.object({
    outcome: z.literal("done"),
    person: z.object({
      id: z.string(),
      role: role.nullable(),
    }),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const removePerson = endpoint({
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/people/{person}",
  input: z.object({
    namespace: z.string(),
    person: z.string(),
  }),
  answer: z.object({
    outcome: z.literal("done"),
  }),
  surface: "web_api",
  caller: "web_session",
});
