import { z } from "zod";

import {
  namedAgentDeparture,
  namedDepartureWork,
  setupLinkSpace,
} from "./accounts";
import { endpoint } from "./endpoint";
import { spaceRole } from "./space-members";

const role = z.enum(["admin", "member"]);
const timestamp = z.iso.datetime({ offset: true });

const personResponse = z.object({
  id: z.string(),
  username: z.string(),
  name: z.string(),
  role: role.nullable(),
  removed_at: timestamp.nullable(),
  left: z.boolean().nullable(),
});

const person = personResponse.extend({
  added_at: timestamp,
  agents: z.number().int().nonnegative(),
  space_role_cap: z.object({ role: spaceRole, set_by: z.string() }).nullish(),
  // The server sends these two to an org's admins and their agents only.
  reach: z.boolean().optional(),
  takes_ownerless: z.enum(["first", "fallback"]).nullable().optional(),
});

export type Person = z.output<typeof person>;

export const acceptSetupLink = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/people",
  input: z.object({
    namespace: z.string(),
    setup_link: z.string(),
    revision: z.number().int().min(1),
    code: z.string().optional(),
    spaces: z.array(z.string()).optional(),
  }),
  answer: z.object({
    outcome: z.literal("done"),
    person: personResponse,
    message: z.string(),
    message_code: z.string().optional(),
    message_values: z.record(z.string(), z.unknown()).optional(),
    spaces: z.array(setupLinkSpace).optional(),
  }),
  surface: "sign_in",
  caller: "web_session",
});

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
    space: z.string().optional(),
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
    confirm: z.boolean(),
    added_at: timestamp.optional(),
    confirmation: z.string().optional(),
  }),
  answer: z.object({
    outcome: z.literal("done"),
  }),
  surface: "web_api",
  caller: "web_session",
});

const count = z.number().int().nonnegative();
const workCounts = {
  tasks_canceled: count,
  planned_tasks_returned: count,
  requests_withdrawn: count,
  goals_released: count,
};

export const personRemovalPreviewItem = z.discriminatedUnion("kind", [
  z.object({
    kind: z.literal("agent"),
    agent_id: z.string(),
    agent_name: z.string(),
    ...workCounts,
    ...namedAgentDeparture,
  }),
  z.object({ kind: z.literal("private_tasks"), ...workCounts, spaces: count }),
  z.object({
    kind: z.literal("withdrawn_requests"),
    space_id: z.string().nullable(),
    space_name: z.string().nullable(),
    space_slug: z.string().nullish(),
    count,
    requests: z.array(namedDepartureWork).optional(),
  }),
  z.object({
    kind: z.literal("requests"),
    space_id: z.string(),
    space_name: z.string(),
    space_slug: z.string().nullish(),
    count,
    recipient: z
      .object({ id: z.string(), username: z.string(), name: z.string() })
      .nullable(),
  }),
  z.object({
    kind: z.literal("private_requests"),
    count,
    unassigned: count,
    spaces: count,
  }),
  z.object({
    kind: z.literal("goal"),
    space_id: z.string(),
    space_name: z.string(),
    space_slug: z.string().nullish(),
    goal_id: z.string(),
    key: z.string(),
    title: z.string(),
    recipient: z.object({
      id: z.string(),
      username: z.string(),
      name: z.string(),
    }),
  }),
  z.object({
    kind: z.literal("private_goals"),
    goals: count,
    spaces: count,
  }),
  z.object({
    kind: z.literal("space_owners"),
    space_id: z.string(),
    space_name: z.string(),
    space_slug: z.string().nullish(),
    owners: z.array(
      z.object({ id: z.string(), username: z.string(), name: z.string() }),
    ),
    private: z.boolean().optional(),
    gains_access: z.boolean().optional(),
    gaining_owner_ids: z.array(z.string()).optional(),
  }),
  z.object({
    kind: z.literal("private_space_owners"),
    spaces: count,
    yours: count,
    access_for_you: count.optional(),
    access_for_others: count.optional(),
  }),
  z.object({
    kind: z.literal("credentials"),
    cli_sign_ins: count,
    tokens: count.optional(),
    webhooks: count.optional(),
  }),
  z.object({
    kind: z.literal("refusal"),
    code: z.string(),
    status: z.union([z.literal(402), z.literal(403), z.literal(409)]),
    sentence: z.string(),
    members: z.record(z.string(), z.unknown()).optional(),
  }),
]);

type PersonRemovalRecord = z.output<typeof personRemovalPreviewItem>;

export type PersonRemovalPreview = {
  access: string;
  items: PersonRemovalRecord[];
  hostLines: string[];
  confirmation?: string;
};

const previewWire = z
  .tuple([z.string()])
  .rest(z.union([z.string(), z.looseObject({ kind: z.string() })]));
const previewKinds = new Set<string>(
  personRemovalPreviewItem.options.map((schema) => schema.shape.kind.value),
);

export function parsePersonRemovalPreview(
  value: unknown,
): PersonRemovalPreview {
  const [access, ...remaining] = previewWire.parse(value);
  const items: PersonRemovalRecord[] = [];
  const hostLines: string[] = [];
  for (const item of remaining) {
    if (typeof item === "string") hostLines.push(item);
    else if (previewKinds.has(item.kind))
      items.push(personRemovalPreviewItem.parse(item));
  }
  return { access, items, hostLines };
}
