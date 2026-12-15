import { z } from "zod";

import type { Endpoint } from "./endpoint";

const scope = z.object({ namespace: z.string(), space: z.string() });

export const taskGroupNames = [
  "waiting_on_people",
  "failed_or_quiet",
  "working",
  "planned",
  "done",
  "canceled",
] as const;
export const taskStates = [
  "planned",
  "working",
  "waiting",
  "done",
  "failed",
  "canceled",
] as const;

const taskSummary = z.object({
  task_id: z.string(),
  key: z.string(),
  title: z.string(),
  state: z.enum(taskStates),
  state_reason: z.string().nullable(),
  state_changed_at: z.string(),
  group: z.enum(taskGroupNames).nullable(),
  person: z.string(),
  agent_id: z.string().nullable(),
  agent_name: z.string().nullable(),
  planner: z.string().nullable(),
  planner_agent_name: z.string().nullable(),
  last_activity_at: z.string(),
  latest_checkpoint: z
    .object({ headline: z.string(), at: z.string() })
    .nullable(),
});

export type TaskSummary = z.output<typeof taskSummary>;

const taskGroup = z.object({
  group: z.enum(taskGroupNames),
  count: z.number().int().nonnegative(),
  next_cursor: z.string().nullable(),
});

export const listTasks = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks",
  input: scope.extend({
    group: z.enum(taskGroupNames).optional(),
    agent: z.string().optional(),
    person: z.string().optional(),
    state: z.enum(taskStates).optional(),
    own_open: z.literal(true).optional(),
    keyword: z.string().optional(),
    limit: z.literal(20),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(taskSummary),
    next_cursor: z.string().nullable(),
    groups: z.array(taskGroup).optional(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
