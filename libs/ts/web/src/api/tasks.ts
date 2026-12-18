import { z } from "zod";

import type { Endpoint } from "./endpoint";
import { requestDecision, requestHold, requestWords } from "./requests";

const scope = z.object({ namespace: z.string(), space: z.string() });

export const taskGroupNames = [
  "waiting_on_people",
  "to_review",
  "failed_or_quiet",
  "returned",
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

const taskFlags = z.array(z.object({ kind: z.string(), words: z.string() }));

const taskReviewState = z.enum([
  "accepted",
  "changes_requested",
  "declined",
  "unreviewed",
]);

const parentTask = z.object({ task_id: z.string(), key: z.string() });
const taskWaitingRequest = z.object({
  id: z.string(),
  key: z.string(),
  kind: z.string(),
  waits_on: z.object({ id: z.string(), name: z.string() }).nullable(),
  asked_at: z.string(),
});

const taskSummary = z.object({
  task_id: z.string(),
  key: z.string(),
  title: z.string(),
  state: z.enum(taskStates),
  attempt: z.number().int().positive(),
  review: taskReviewState.nullable().optional(),
  review_words: z.string().nullable(),
  review_reason: z.string().nullable(),
  review_revision: z.number().int().nonnegative().nullable(),
  review_request: taskWaitingRequest.nullable().optional(),
  state_reason: z.string().nullable(),
  state_changed_at: z.string(),
  group: z.enum(taskGroupNames).nullable(),
  person: z.string(),
  agent_id: z.string().nullable(),
  holder_id: z.string().nullable().optional(),
  agent_name: z.string().nullable(),
  parent: parentTask.nullable().optional(),
  planner: z.string().nullable(),
  planner_agent_name: z.string().nullable(),
  last_activity_at: z.string(),
  flags: taskFlags,
  waiting_request: taskWaitingRequest.nullish(),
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
    own: z.boolean().optional(),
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

const taskPath = scope.extend({ task: z.string() });

/** A task's key or ID. */
export const taskRef = z
  .string()
  .regex(/^(?:T-[1-9][0-9]*|[0-7][0-9a-hjkmnp-tv-z]{25})$/u);

const taskCheckpoint = z.object({
  id: z.string(),
  at: z.string(),
  agent: z.object({ id: z.string(), name: z.string() }),
  headline: z.string(),
  body: z.string().nullable(),
  steps: z.object({ done: z.number().int(), of: z.number().int() }).nullable(),
  chapter: z.number().int(),
});

const resultLink = z.object({
  address: z.string(),
  source: z.string().optional(),
  source_kind: z.string().optional(),
  title: z.string().optional(),
  role: z.enum(["evidence", "produced", "used"]).optional(),
  version: z.string().optional(),
  status: z.string().optional(),
  status_at: z.string().optional(),
  audience: z.unknown().optional(),
  recorded_for_person_id: z.string(),
  recorded_for_name: z.string(),
});

const resultDeliverableFile = z.object({
  id: z.string(),
  key: z.string(),
  name: z.string(),
  title: z.string(),
  kind: z.string(),
  summary: z.string().optional(),
  role: z.enum(["requested", "supporting"]).optional(),
  text: z.string().optional(),
  agent_id: z.string(),
  agent_name: z.string(),
  size: z.number().int().optional(),
  scanned: z.boolean().optional(),
  link: resultLink.optional(),
  created_at: z.string(),
  completed_at: z.string(),
});

const resultDeliverableTombstone = z.object({
  key: z.string(),
  tombstone: z.string(),
  name: z.string(),
  role: z.enum(["requested", "supporting", "link"]),
});

const resultDecision = z.object({
  choice: z.string(),
  reason: z.string().nullable(),
  alternatives_ruled_out: z.string().nullable(),
  dead_ends: z.string().nullable(),
  checkpoint: z.string().nullable(),
});

const verifiedOutcome = z.object({
  id: z.string(),
  pass: z.boolean(),
  by: z.object({
    kind: z.enum(["agent", "person"]),
    id: z.string(),
    name: z.string(),
  }),
  evidence: z.string().nullable(),
  note: z.string().nullable(),
  at: z.string(),
  independent: z.boolean(),
});

const resultVerifiedItem = z.object({
  key: z.string(),
  what: z.string(),
  outcome: z.enum(["pass", "fail", "not_run"]),
  evidence: z.string().nullable(),
  checkpoint: z.string().nullable(),
  state: z.enum(["checked", "claimed_pass", "failed", "not_run"]),
  state_line: z.string(),
  outcomes: z.array(verifiedOutcome),
});

const resultOpenNote = z.object({
  kind: z.enum(["note", "watch_for"]),
  text: z.string(),
  if_happens: z.string().nullable(),
  checkpoint: z.string().nullable(),
});

const resultConfidence = z.object({
  level: z.enum(["high", "medium", "low"]),
  reason: z.string(),
});

const resultSection = z.enum([
  "headline",
  "deliverables",
  "decisions",
  "verified",
  "open",
  "next",
  "confidence",
]);

const taskResult = z.object({
  headline: z.string().nullable(),
  deliverables: z.array(
    z.union([resultDeliverableFile, resultDeliverableTombstone]),
  ),
  decisions: z.array(resultDecision),
  verified: z.array(resultVerifiedItem),
  verified_count: z.string().optional(),
  open: z.array(resultOpenNote),
  next: z.string().nullable(),
  confidence: resultConfidence.nullable(),
  empty_sections: z.array(resultSection),
});

const taskFailure = z.object({
  reason: z.string(),
  source: z.enum(["agent", "rule"]),
  tried: z.string().nullable(),
  needs: z.string().nullable(),
  next: z.string().nullable(),
});

const taskResultVersion = z.object({
  version: z.number().int(),
  result: taskResult,
  person: z.string(),
  agent_id: z.string(),
  agent_name: z.string(),
  created_at: z.string(),
});

const storedTaskFile = z.object({
  id: z.string(),
  key: z.string(),
  agent_id: z.string(),
  agent_name: z.string(),
  file_name: z.string(),
  summary: z.string(),
  role: z.enum(["requested", "supporting"]),
  size: z.number().int(),
  scanned: z.boolean(),
  created_at: z.string(),
  completed_at: z.string(),
});

const linkedTaskFile = z.object({
  id: z.string(),
  summary: z.string().optional(),
  link: z.object({ address: z.string(), title: z.string().optional() }),
});

const taskFile = z.union([storedTaskFile, linkedTaskFile]);

const page = <Item extends z.ZodType>(item: Item) =>
  z.object({ items: z.array(item), next_cursor: z.string().nullable() });

const taskOutlinePage = page(taskCheckpoint);
export const taskResultPage = page(taskResultVersion);

const taskDetail = z.object({
  flags: taskFlags,
  waiting_requests: z.array(taskWaitingRequest),
  space: z.object({ id: z.string(), slug: z.string(), name: z.string() }),
  parent: parentTask.nullable(),
  key: z.string(),
  task_id: z.string(),
  title: z.string(),
  state: z.enum(taskStates),
  review: taskReviewState.nullable().optional(),
  review_request: taskWaitingRequest.nullable().optional(),
  person: z.string(),
  person_id: z.string(),
  agent_id: z.string().nullable(),
  agent_name: z.string().nullable(),
  holder_id: z.string().nullable(),
  holder: z.string().nullable(),
  state_reason: z.string().nullable(),
  planner: z.string().nullable(),
  planner_agent_id: z.string().nullable(),
  planner_agent_name: z.string().nullable(),
  last_activity_at: z.string(),
  latest_checkpoint: z
    .object({ headline: z.string(), at: z.string() })
    .nullable(),
  group: z.enum(taskGroupNames).nullable(),
  state_changed_at: z.string(),
  checkpoint_count: z.number().int().nonnegative(),
  state_changed_by: z.string().nullable(),
  state_changed_agent_id: z.string().nullable(),
  state_changed_agent_name: z.string().nullable(),
  result: taskResult.nullable(),
  result_version: z.number().int(),
  failure: taskFailure.nullable().optional(),
  cancel_reason: z.object({ words: z.string() }).nullable(),
  side_effects: z.string().nullable().optional(),
  created_at: z.string(),
  started_at: z.string().nullable(),
  ended_at: z.string().nullable(),
  files: z.array(taskFile),
  outline: taskOutlinePage.optional(),
  results: taskResultPage.optional(),
});

export type TaskDetail = z.output<typeof taskDetail>;
export type TaskCheckpoint = z.output<typeof taskCheckpoint>;
export type TaskResult = z.output<typeof taskResult>;
export type TaskResultVersion = z.output<typeof taskResultVersion>;
export type TaskFile = z.output<typeof taskFile>;

export const readTask = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
  input: taskPath
    .extend({
      include_outline: z.boolean().optional(),
      include_results: z.boolean().optional(),
      limit: z.number().int().min(1).max(100).optional(),
      cursor: z.string().optional(),
    })
    .refine(({ include_outline, include_results }) => {
      return !(include_outline && include_results);
    }),
  answer: taskDetail,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const readTaskOutline = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline",
  input: taskPath.extend({
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: taskOutlinePage,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const taskRequestScope = scope.extend({ request: z.string() });
const requestWriteResult = z.looseObject({
  outcome: z.enum(["done", "waiting", "partly_done"]),
  hold: requestHold.nullable().optional(),
  detail: z.string().optional(),
});

export const getTaskRequest = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
  input: taskRequestScope,
  answer: z.object({
    id: z.string(),
    key: z.string().nullable(),
    kind: z.string(),
    verb: z.string(),
    status: z.string(),
    requester_agent_name: z.string().nullable(),
    waits_on: z.object({ id: z.string(), name: z.string() }).nullable(),
    words: requestWords.nullable(),
    hold: requestHold.nullable(),
    decisions: z.array(requestDecision),
    created_at: z.string(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type TaskRequestDetail = z.output<typeof getTaskRequest.answer>;

export const answerTaskRequest = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/answer",
  input: z.union([
    taskRequestScope
      .extend({ version: z.int().positive(), text: z.string().trim().min(1) })
      .strict(),
    taskRequestScope
      .extend({
        version: z.int().positive(),
        option: z.string(),
        hold: z.literal(true),
      })
      .strict(),
    taskRequestScope
      .extend({ version: z.int().positive(), undo: z.literal(true) })
      .strict(),
  ]),
  answer: requestWriteResult,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const approveTaskRequest = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve",
  input: taskRequestScope.extend({ version: z.int().positive() }).strict(),
  answer: requestWriteResult,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const declineTaskRequest = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/decline",
  input: taskRequestScope
    .extend({ version: z.int().positive(), reason: z.string().optional() })
    .strict(),
  answer: requestWriteResult,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const cancelTask = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel",
  input: taskPath
    .extend({ reason: z.string(), confirm: z.literal(true).optional() })
    .strict(),
  answer: taskDetail.extend({
    outcome: z.enum(["done", "partly_done", "waiting"]),
    removed: z.array(z.string()).optional(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
