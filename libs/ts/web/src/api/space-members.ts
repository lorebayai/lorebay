import { z } from "zod";

import { vendor } from "./decision-review";
import { endpoint } from "./endpoint";
import { listSpaceRequestRows } from "./requests";

const openRequestRow = listSpaceRequestRows.answer.shape.items.element;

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
    vendor: vendor.optional(),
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
  space_role_cap: z.object({ role: spaceRole, set_by: z.string() }).nullish(),
  through_reach: z.boolean().optional(),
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
  person_id: z.uuid(),
  username: z.string(),
  name: z.string(),
  role: spaceRole,
  agent_name: z.string().optional(),
  agent_id: z.string().optional(),
});

export type SpaceMemberWrite = z.infer<typeof memberWriteAnswer>;

export const listMembers = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/members",
  input: scope.extend({
    kind: z.literal("person").optional(),
    q: z.string().optional(),
    limit: z.literal(100),
    cursor: z.string().optional(),
    former: z.boolean().optional(),
  }),
  answer: spaceMembersPage,
  surface: "web_api",
  caller: "web_session",
});

export const spaceRequestAsker = z.discriminatedUnion("kind", [
  z.object({
    kind: z.literal("agent"),
    id: z.string(),
    name: z.string(),
    sponsor: z.object({
      id: z.string(),
      username: z.string().optional(),
      name: z.string(),
    }),
    vendor: vendor.optional(),
  }),
  z.object({
    kind: z.literal("person"),
    id: z.string(),
    name: z.string(),
    former: z.boolean().optional(),
  }),
]);

export const spaceRequestSummary = z.object({
  id: z.string(),
  key: z.string().nullable(),
  kind: z.string(),
  status: z.string(),
  state: z.string().optional(),
  blocking: z.boolean().optional(),
  asked_at: timestamp,
  asker: spaceRequestAsker.optional(),
  requester_agent_id: z.string().nullable(),
  waits_on: z
    .object({
      id: z.string(),
      username: z.string().optional(),
      name: z.string(),
    })
    .nullable(),
  task: z
    .object({
      task_id: z.string(),
      key: z.string(),
    })
    .nullable(),
  agent_join: z
    .object({
      state: z.string(),
      waiting_on: z.array(z.string()),
    })
    .optional(),
});

export type SpaceRequestSummary = z.output<typeof spaceRequestSummary> & {
  record?: z.output<typeof openRequestRow>;
};

export const listSpaceRequests = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests",
  input: scope.extend({
    status: z.string().optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(
      spaceRequestSummary.and(
        openRequestRow.transform((record) => ({ record })).or(z.object({})),
      ),
    ),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
});

export const addMember = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/members",
  input: scope.extend({
    person: z.string(),
    role: spaceRole.optional(),
  }),
  answer: memberWriteAnswer,
  surface: "web_api",
  caller: "web_session",
});

export const changeMember = endpoint({
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
  input: memberScope.extend({
    role: spaceRole,
    confirm: z.boolean().optional(),
    confirmation: z.string().optional(),
    sponsor: z.string().optional(),
  }),
  answer: memberWriteAnswer,
  surface: "web_api",
  caller: "web_session",
});

export const leaveSpace = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/leave",
  input: scope.extend({
    confirm: z.boolean(),
    confirmation: z.string().optional(),
    goals: z.record(z.string(), z.string()).optional(),
    requests: z.string().optional(),
  }),
  answer: z.object({
    outcome: writeOutcome,
  }),
  surface: "web_api",
  caller: "web_session",
});

const count = z.number().int().nonnegative();

const previewPerson = z.object({
  id: z.string(),
  username: z.string(),
  name: z.string(),
});

export const spaceMemberPreviewGoal = z.object({
  kind: z.literal("goal"),
  goal_id: z.string(),
  key: z.string(),
  title: z.string(),
  recipient: previewPerson,
});

export const spaceMemberPreviewAgent = z.object({
  kind: z.literal("agent"),
  agent_id: z.string(),
  agent_name: z.string(),
  tasks_canceled: count,
  planned_tasks_returned: count,
  requests_withdrawn: count,
  goals_released: count,
});

export const spaceMemberPreviewRequests = z.object({
  kind: z.literal("requests"),
  count,
  recipient: previewPerson,
});

/** Task offers that end unanswered, apart from those counted under an agent. */
export const spaceMemberPreviewWithdrawn = z.object({
  kind: z.literal("withdrawn_requests"),
  count,
});

export const spaceMemberPreviewItem = z.discriminatedUnion("kind", [
  spaceMemberPreviewGoal,
  spaceMemberPreviewAgent,
  spaceMemberPreviewRequests,
  spaceMemberPreviewWithdrawn,
]);

export type SpaceMemberPreviewGoal = z.output<typeof spaceMemberPreviewGoal>;
export type SpaceMemberPreviewAgent = z.output<typeof spaceMemberPreviewAgent>;
export type SpaceMemberPreviewRequests = z.output<
  typeof spaceMemberPreviewRequests
>;

/** What a sheet keeps of a preview beside its facts. */
export type ShownPreview = {
  /** Sent back unchanged with the confirming call. */
  confirmation?: string;
  /** The facts grew after the sheet opened. */
  changed?: boolean;
};

export type SpaceMemberPreview = {
  lines: string[];
  goals: SpaceMemberPreviewGoal[];
  agents: SpaceMemberPreviewAgent[];
  requests: SpaceMemberPreviewRequests[];
  requestsWithdrawn: number;
};

const memberPreviewWire = z.array(
  z.union([z.string(), z.looseObject({ kind: z.string() })]),
);
const previewKinds = new Set<string>(
  spaceMemberPreviewItem.options.map((schema) => schema.shape.kind.value),
);

export function parseSpaceMemberPreview(value: unknown): SpaceMemberPreview {
  const entries = memberPreviewWire.parse(value);
  const lines: string[] = [];
  const goals: SpaceMemberPreviewGoal[] = [];
  const agents: SpaceMemberPreviewAgent[] = [];
  const requests: SpaceMemberPreviewRequests[] = [];
  let requestsWithdrawn = 0;
  for (const item of entries) {
    if (typeof item === "string") {
      if (item.trim()) lines.push(item);
      continue;
    }
    if (!previewKinds.has(item.kind)) continue;
    const parsed = spaceMemberPreviewItem.parse(item);
    if (parsed.kind === "goal") goals.push(parsed);
    else if (parsed.kind === "agent") agents.push(parsed);
    else if (parsed.kind === "requests") requests.push(parsed);
    else requestsWithdrawn += parsed.count;
  }
  return { lines, goals, agents, requests, requestsWithdrawn };
}
export const removeMember = endpoint({
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
  input: memberScope.extend({
    confirm: z.boolean(),
    confirmation: z.string().optional(),
  }),
  answer: z.object({
    outcome: writeOutcome,
  }),
  surface: "web_api",
  caller: "web_session",
});
