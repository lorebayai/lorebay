import { z } from "zod";
import { asker } from "./requests";

import { goalTerms } from "./decision-review";
import type { Endpoint } from "./endpoint";
import { erasedVersionSchema, fileVersionSelector } from "./files";
import { knowledgeProvenance } from "./knowledge";
import { spaceRole } from "./space-members";
import { spaceAccessRecord } from "./space-settings";
import { foundSpace, memberSpace, openSpace } from "./spaces";

const time = z.iso.datetime({ precision: 3 });
const scope = z.object({ namespace: z.string(), space: z.string() });
const space = z.object({ id: z.string(), slug: z.string() });
const namedSpace = space.extend({ name: z.string() });
const keyed = z.object({ id: z.string(), key: z.string() });
const taskRef = z.object({ task_id: z.string(), key: z.string() });
const version = z.number().int().positive().optional();
const attachment = z.object({
  goal: keyed.optional(),
  check: keyed.optional(),
  entry: keyed.optional(),
  proposal: keyed.optional(),
});
const file = keyed.extend({ name: z.string() });

export const getSpace = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}",
  input: scope,
  answer: z.union([
    memberSpace.extend({
      caller_person: z.string(),
      ...spaceAccessRecord,
      agent_ok: z.boolean().optional(),
      agent_role: spaceRole.optional(),
    }),
    openSpace.extend({ joinable: z.literal(true) }),
    foundSpace,
  ]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const checksPassed = z.string().transform((value, ctx) => {
  const match = /^Checks (\d+) of (\d+)$/u.exec(value);
  if (!match) {
    ctx.addIssue({
      code: "custom",
      message: "Expected Checks <passed> of <total>",
    });
    return z.NEVER;
  }
  const passed = Number(match[1]);
  const total = Number(match[2]);
  if (passed > total) {
    ctx.addIssue({
      code: "custom",
      message: "Passed checks exceed total",
    });
    return z.NEVER;
  }
  return { passed, total };
});

export const listSpaceGoals = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals",
  input: scope.extend({
    view: z
      .enum(["active", "waiting", "mine", "repeating", "finished"])
      .optional(),
    order: z.enum(["health", "deadline"]).optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(
      keyed.extend({
        id: z.uuid(),
        title: z.string(),
        state: z.enum(["proposed", "active", "achieved", "dropped"]),
        owner: z.object({ id: z.uuid(), name: z.string() }),
        health: z.object({
          health: z
            .enum([
              "at_risk",
              "blocked_goal",
              "off_track",
              "on_track",
              "proposed",
              "update_missing",
            ])
            .nullable(),
          reason: z.string(),
        }),
        checks_passed: checksPassed,
      }),
    ),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getGoal = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}",
  input: scope.extend({ goal: z.string(), v: version }),
  answer: keyed.extend({
    title: z.string(),
    space,
    state: z
      .enum(["proposed", "active", "achieved", "dropped", "declined"])
      .optional(),
    owner: z.object({ id: z.uuidv7(), name: z.string() }).optional(),
    terms: goalTerms.extend({ made: z.object({ at: time }) }).optional(),
    proposed: z.object({ version: z.number().int().positive() }).nullish(),
    revision: z.number().int().positive(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const taskFlag = z.object({ kind: z.string(), words: z.string() });

export const getTask = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
  input: scope.extend({ task: z.string(), attempt: version }),
  answer: taskRef.extend({
    title: z.string(),
    space: namedSpace,
    flags: z.array(taskFlag),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const requestPerson = z.object({ id: z.string(), name: z.string() });
const requestDecision = z.object({ operation: z.string() });

const request = z.object({
  id: z.string(),
  key: z.string().nullable(),
  link: z
    .string()
    .nullish()
    .transform((link) => link ?? undefined),
  kind: z.string(),
  // Host request kinds supply their own verb.
  verb: z.string().optional(),
  status: z.enum([
    "approved",
    "pending",
    "rejected",
    "resolved",
    "stale",
    "withdrawn",
  ]),
  requested_by: z.string(),
  requester_agent_name: z.string().nullable(),
  asker: asker.optional(),
  waits_on: requestPerson.nullable(),
  task: z.object({ key: z.string() }).nullable(),
  target: z
    .object({
      kind: z.string(),
      key: z.string().nullable(),
      path: z.string().default(""),
      title: z.string(),
    })
    .nullable(),
  proposals: z.array(z.object({ decisions: z.array(requestDecision) })),
  space: namedSpace.nullable(),
  agent_join: z.object({ state: z.string() }).optional(),
  resolution: z.object({ decision: z.string() }).nullish(),
  words: z
    .object({
      question: z.string().optional(),
      action: z.string().optional(),
      erased_at: time.optional(),
    })
    .nullish(),
  decisions: z.array(requestDecision),
});

export const getRequest = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
  input: scope.extend({ request: z.string() }),
  answer: request,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getNamespaceRequest = {
  ...getRequest,
  path: "/v1/namespaces/{namespace}/requests/{request}",
  input: z.object({ namespace: z.string(), request: z.string() }),
  answer: request,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getKnowledge = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}",
  input: scope.extend({ entry: z.string(), r: version }),
  answer: keyed.extend({
    path: z.string(),
    name: z.string(),
    space: space.optional(),
    version: z.number().int().nullish(),
    kind: z.enum(["content", "deletion"]).nullish(),
    provenance: knowledgeProvenance.nullish(),
    moved_notice: z.string().optional(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

/** Lists file groups, including attachments under their checks. */
export const listFiles = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files",
  input: scope.extend({
    goal: z.string().optional(),
    group: z.enum(["task", "goal"]).optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(
      z.object({
        goal: keyed.nullish(),
        check: keyed.nullish(),
        files: z.array(file),
      }),
    ),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

/** Reads a file by ID or key, including its attachment identity. */
export const getFile = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
  input: scope.extend({ file: z.string(), v: fileVersionSelector.optional() }),
  answer: z.union([
    erasedVersionSchema,
    file.extend({
      title: z.string().optional(),
      version: z.number().int().positive().optional(),
      space: space.optional(),
      task: taskRef.nullish(),
      attached_to: attachment.nullish(),
    }),
  ]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

/** Streams the completed file bytes by key or ID. */
export const readFileContent = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/content",
  input: scope.extend({
    file: z.string().min(1),
    v: fileVersionSelector.optional(),
  }),
  answer: z.unknown(),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
