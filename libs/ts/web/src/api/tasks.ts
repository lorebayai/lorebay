import { z } from "zod";

import { vendor } from "./decision-review";
import type { Endpoint } from "./endpoint";
import { fileAdderSchema, fileStateSchema, linkReportsSchema } from "./files";
import type { RequestWriteResult } from "./inbox-decisions";
import {
  decisionChannel,
  getPersonRequest,
  requestDetail,
  requestRelay,
  type PersonRequestDetail,
} from "./requests";

const scope = z.object({ namespace: z.string(), space: z.string() });

export const taskGroupNames = [
  "waiting_on_you",
  "needs_a_look",
  "working",
  "planned",
  "done",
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

const taskReviewStates = [
  "unreviewed",
  "changes_requested",
  "accepted",
  "declined",
] as const;

export const taskReturnTags = [
  "has_errors",
  "incomplete",
  "needs_evidence",
] as const;

export const taskDeclineReasons = [
  "duplicate",
  "not_needed",
  "wrong_approach",
] as const;

export type TaskReviewState = (typeof taskReviewStates)[number];
export type TaskReturnTag = (typeof taskReturnTags)[number];
export type TaskDeclineReason = (typeof taskDeclineReasons)[number];

const taskPath = scope.extend({ task: z.string() });

/** A task's key or ID. */
export const taskRef = z
  .string()
  .regex(/^(?:T-[1-9][0-9]*|[0-7][0-9a-hjkmnp-tv-z]{25})$/u);

export const taskId = z.string().regex(/^[0-7][0-9a-hjkmnp-tv-z]{25}$/u);

export const verifiedItemKey = z.string().regex(/^V-[1-9][0-9]*$/u);

const parentTask = z.object({ task_id: z.string(), key: z.string() });
const taskWaitingRequest = z.object({
  id: z.string(),
  key: z.string(),
  kind: z.string(),
  blocking: z.boolean().default(true),
  waits_on: z.object({ id: z.string(), name: z.string() }).nullable(),
  asked_at: z.string(),
});

const verdictNotMe = z
  .discriminatedUnion("operation", [
    z.object({
      operation: z.literal("not_me_request"),
      request: z.object({ id: z.uuidv7() }),
    }),
    z.object({
      operation: z.literal("not_me_task"),
      task: z.object({ task_id: taskId }),
    }),
  ])
  .and(
    z.object({
      state: z.enum(["available", "voided"]),
      mode: z.literal("preview"),
      decision: z.uuidv7(),
    }),
  );

export const taskVerdict = z.object({
  id: z.string(),
  sequence: z.number().int(),
  version: z.number().int().positive(),
  verdict: z.enum(taskReviewStates),
  by: z.object({ id: z.string(), name: z.string() }),
  at: z.string(),
  ...decisionChannel,
  own_party: z.boolean(),
  words: z.string(),
  reason: z.string().nullable(),
  tag: z.enum(taskReturnTags).nullable(),
  decline_reason: z.enum(taskDeclineReasons).nullable(),
  decline_of: parentTask.nullable(),
  relay: requestRelay.nullable().optional(),
  not_me: verdictNotMe.nullish(),
  voided_by: z
    .object({ id: z.string(), name: z.string() })
    .nullable()
    .optional(),
});

export type TaskVerdictResponse = z.output<typeof taskVerdict>;

const taskGoal = z.object({
  id: z.string(),
  key: z.string(),
  title: z.string(),
});

const sponsor = z
  .object({ id: z.string(), name: z.string(), former: z.boolean().optional() })
  .optional();

const taskSummaryFields = {
  short_link: z.string().nullish(),
  parent: parentTask.nullable().optional(),
  goal: taskGoal.nullable().optional(),
  task_id: z.string(),
  key: z.string(),
  title: z.string(),
  state: z.enum(taskStates),
  attempt: z.number().int().positive(),
  review: z.enum(taskReviewStates).nullable(),
  review_words: z.string().nullable(),
  review_reason: z.string().nullable(),
  review_revision: z.number().int().nonnegative().nullable(),
  state_reason: z.string().nullable(),
  state_reason_code: z.string().nullable().optional(),
  state_reason_values: z.record(z.string(), z.unknown()).nullable().optional(),
  state_changed_at: z.string(),
  group: z.string().nullable(),
  person: z.string(),
  person_id: z.string(),
  person_former: z.boolean().optional(),
  agent_id: z.string().nullable(),
  holder_id: z.string().nullable().optional(),
  agent_name: z.string().nullable(),
  agent_vendor: vendor.optional(),
  agent_sponsor: sponsor,
  holder: z.string().nullable().optional(),
  planner: z.string().nullable(),
  planner_agent_id: z.string().nullable().optional(),
  planner_agent_name: z.string().nullable(),
  planner_agent_vendor: vendor.optional(),
  planner_agent_sponsor: sponsor,
  last_activity_at: z.string(),
  review_request: taskWaitingRequest.nullable(),
  claim: z.object({ lapses_at: z.string(), lapsed: z.boolean() }).nullish(),
  flags: taskFlags,
  waiting_request: taskWaitingRequest.nullish(),
  latest_checkpoint: z
    .object({ headline: z.string(), at: z.string() })
    .nullable(),
};

export const taskSummary = z.object(taskSummaryFields);

export type TaskSummary = z.output<typeof taskSummary>;

export const webTaskSummary = taskSummary.extend({
  group: z.enum(taskGroupNames).nullable(),
});

export type WebTaskSummary = z.output<typeof webTaskSummary>;

export const sponsorQuestionTask = taskSummary.pick({
  task_id: true,
  person_id: true,
  person: true,
  agent_id: true,
  agent_name: true,
  state: true,
  flags: true,
});
export type SponsorQuestionTask = z.output<typeof sponsorQuestionTask>;

const taskGroup = z.object({
  group: z.enum(taskGroupNames),
  count: z.number().int().nonnegative(),
  next_cursor: z.string().nullable(),
  has_failed: z.boolean().optional(),
});

export const taskListPrompt = z.discriminatedUnion("kind", [
  z.object({
    kind: z.literal("connect"),
    label: z.string(),
    connected_tool: z.string().nullable(),
    join_prompt: z.string().nullable(),
    connect_message: z.string().nullable(),
    connect_step: z.string().nullable(),
  }),
  z.object({
    kind: z.literal("copy"),
    agent: z.object({ id: z.string(), name: z.string() }).nullable(),
    label: z.string(),
    text: z.string(),
  }),
]);

export const listTasks = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks",
  input: scope.extend({
    group: z.enum(taskGroupNames).optional(),
    agent: z.string().optional(),
    person: z.string().optional(),
    goal: z.string().optional(),
    state: z.enum(taskStates).optional(),
    own: z.boolean().optional(),
    keyword: z.string().optional(),
    without_prompt: z.boolean().optional(),
    limit: z.number().int().min(1).max(100),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    space: z
      .object({
        id: z.string(),
        slug: z.string(),
        name: z.string(),
      })
      .nullable()
      .optional(),
    items: z.array(webTaskSummary),
    next_cursor: z.string().nullable(),
    groups: z.array(taskGroup).optional(),
    prompt: taskListPrompt.optional(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const taskOutcomeKind = z.enum(["declined", "failed", "returned"]);

export const taskOutcomeItem = z.object({
  id: z.string(),
  kind: taskOutcomeKind,
  at: z.string(),
  task: z.object({ id: z.string(), key: z.string(), title: z.string() }),
  result: z.object({ id: z.string(), version: z.number().int() }).nullable(),
  agent: z.object({ id: z.string(), name: z.string() }).nullable(),
  reason_code: z.string().nullable(),
  reason: z.string().nullable(),
});

export type TaskOutcomeItem = z.output<typeof taskOutcomeItem>;

export const listTaskOutcomes = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/outcomes",
  input: scope.extend({
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    space: z.object({ id: z.string(), slug: z.string(), name: z.string() }),
    items: z.array(taskOutcomeItem),
    next_cursor: z.string().nullable(),
  }),
  surface: "returned_failed",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const taskCheckpoint = z.object({
  id: z.string(),
  at: z.string(),
  agent: z.object({ id: z.string(), name: z.string() }),
  agent_vendor: vendor.optional(),
  agent_sponsor: sponsor,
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
  reports: linkReportsSchema,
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
  version: z.number().int().positive().optional(),
  version_id: z.string().optional(),
  hash: z.string().optional(),
  state: fileStateSchema.optional(),
  scanned: z.boolean().optional(),
  link: resultLink.optional(),
  created_at: z.string(),
  completed_at: z.string(),
});

const resultDeliverableTombstone = z.object({
  key: z.string(),
  tombstone: z.string(),
  tombstone_code: z.string().optional(),
  tombstone_values: z.record(z.string(), z.unknown()).optional(),
  name: z.string(),
  role: z.enum(["requested", "supporting", "link"]),
});

export const resultDecision = z.object({
  choice: z.string(),
  reason: z.string().nullable(),
  alternatives_ruled_out: z.string().nullable(),
  dead_ends: z.string().nullable(),
  checkpoint: z.string().nullable(),
});

export const verifiedOutcome = z.object({
  id: z.string(),
  pass: z.boolean(),
  by: z.object({
    kind: z.enum(["agent", "person"]),
    id: z.string(),
    name: z.string(),
    vendor: vendor.optional(),
    sponsor,
  }),
  evidence: z.string().nullable(),
  note: z.string().nullable(),
  at: z.string(),
  independent: z.boolean(),
});

export const resultVerifiedItem = z.object({
  key: z.string(),
  what: z.string(),
  outcome: z.enum(["pass", "fail", "not_run"]),
  evidence: z.string().nullable(),
  evidence_file_key: z.string().optional(),
  evidence_tombstone: resultDeliverableTombstone.optional(),
  checkpoint: z.string().nullable(),
  state: z.enum(["checked", "claimed_pass", "failed", "not_run"]),
  state_line: z.string(),
  outcomes: z.array(verifiedOutcome),
});

const notePassage = z.object({
  file: z.object({ id: z.string(), key: z.string(), name: z.string() }),
  version: z.number().int(),
  lines: z.object({ start: z.number().int(), end: z.number().int() }),
  quote: z.string(),
});

export const resultOpenNote = z.object({
  kind: z.enum(["note", "watch_for"]),
  text: z.string(),
  if_happens: z.string().nullable(),
  checkpoint: z.string().nullable(),
  passage: notePassage.nullish(),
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

export const taskResult = z.object({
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

export const taskResultVersion = z.object({
  version: z.number().int(),
  result: taskResult,
  person: z.string(),
  person_id: z.string().optional(),
  agent_id: z.string(),
  agent_name: z.string(),
  agent_vendor: vendor.optional(),
  agent_sponsor: sponsor,
  created_at: z.string(),
  review: z.enum(taskReviewStates),
  review_words: z.string(),
  review_revision: z.number().int().nonnegative(),
  verdicts: z.array(taskVerdict),
});

export type VerifiedOutcomeResponse = z.output<typeof verifiedOutcome>;
export type VerifiedItemResponse = z.output<typeof resultVerifiedItem>;

const storedTaskFile = z.object({
  id: z.string(),
  key: z.string(),
  agent_id: z.string().optional(),
  agent_name: z.string().optional(),
  added_by: fileAdderSchema.optional(),
  file_name: z.string(),
  summary: z.string().optional(),
  role: z.enum(["requested", "supporting"]),
  size: z.number().int(),
  scanned: z.boolean(),
  version: z.number().int().positive(),
  version_id: z.string().optional(),
  hash: z.string(),
  state: fileStateSchema,
  created_at: z.string(),
  completed_at: z.string(),
});

const linkedTaskFile = z.object({
  id: z.string(),
  summary: z.string().optional(),
  link: z.object({
    address: z.string(),
    title: z.string().optional(),
    reports: linkReportsSchema,
  }),
});

const taskFile = z.union([storedTaskFile, linkedTaskFile]);

const page = <Item extends z.ZodType>(item: Item) =>
  z.object({ items: z.array(item), next_cursor: z.string().nullable() });

export const taskOutlinePage = page(taskCheckpoint);
export const taskResultPage = page(taskResultVersion);

const taskLink = z.object({
  task_id: z.string(),
  key: z.string(),
  title: z.string(),
  state: z.enum(taskStates),
  quiet: z.literal(true).optional(),
  agent_name: z.string().nullable(),
  agent_vendor: vendor.optional(),
  agent_sponsor: sponsor,
});

const taskDetail = z.object({
  ...taskSummaryFields,
  waiting_requests: z.array(taskWaitingRequest),
  offer: z
    .object({
      request_id: z.string(),
      key: z.string(),
      to: z.object({ id: z.string(), name: z.string() }),
      taken: z.boolean(),
    })
    .nullish(),
  offering: z.enum(["by_agent", "by_hand"]).optional(),
  space: z.object({ id: z.string(), slug: z.string(), name: z.string() }),
  parent: parentTask.nullable(),
  person_id: z.string(),
  holder_id: z.string().nullable(),
  holder: z.string().nullable(),
  planner_agent_id: z.string().nullable(),
  checkpoint_count: z.number().int().nonnegative(),
  state_changed_by: z.string().nullable(),
  state_changed_agent_id: z.string().nullable(),
  state_changed_agent_name: z.string().nullable(),
  state_changed_agent_vendor: vendor.optional(),
  state_changed_agent_sponsor: sponsor,
  result: taskResult.nullable(),
  result_version: z.number().int(),
  verdicts: z.array(taskVerdict),
  used_by: z
    .object({ id: z.string(), name: z.string(), sponsor })
    .nullable()
    .optional(),
  hears_next_chat: z.literal(true).optional(),
  agent_active: z.boolean().optional(),
  sponsor_can_rework: z.boolean().optional(),
  return_reason: z.string().nullable(),
  return_tag: z.enum(taskReturnTags).nullable(),
  failure: taskFailure.nullable().optional(),
  cancel_reason: z.object({ words: z.string() }).nullable(),
  side_effects: z.string().nullable().optional(),
  created_at: z.string(),
  started_at: z.string().nullable(),
  ended_at: z.string().nullable(),
  brief: z.string().nullable(),
  blocked_by: z.array(taskLink),
  blocks: z.array(taskLink),
  subtasks: z.array(taskLink).optional(),
  more_subtasks: z.string().optional(),
  knowledge: z.array(z.object({ path: z.string(), removed: z.boolean() })),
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

export const readTaskById = {
  ...readTask,
  path: "/v1/namespaces/{namespace}/tasks/{task}",
  input: z.object({ namespace: z.string(), task: taskId }),
} as const;

/** The task details for an authorized Inbox result review. */
export const readInboxTask = {
  ...readTaskById,
  input: readTaskById.input.extend({
    include_outline: z.literal(true),
    limit: z.number().int().min(1).max(100),
  }),
} as const;

/** A read by ID alone that records the sponsor's opening of a failed task. */
export const openTask = {
  ...readTaskById,
  input: readTaskById.input.extend({
    opening: z.uuid(),
  }),
  answer: z.unknown(),
  surface: "opened_signal",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const readTaskHistory = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/history",
  input: taskPath.extend({
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: taskOutlinePage.extend({ count: z.number().int().nonnegative() }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const taskRequestScope = scope.extend({ request: z.string().min(1) });

export const getTaskRequest = {
  ...getPersonRequest,
  input: taskRequestScope,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type TaskRequestDetail = PersonRequestDetail;
export type { RequestWriteResult };

export const fileTask = {
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
  input: taskPath.extend({ goal: z.string().min(1) }).strict(),
  answer: taskDetail.extend({
    outcome: z.enum(["done", "partly_done", "waiting"]),
    removed: z.array(z.string()).optional(),
  }),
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

export const offerTask = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/offer",
  input: taskPath
    .extend({ task: taskRef, to: z.uuidv7(), note: z.string().optional() })
    .strict(),
  answer: requestDetail
    .pick({ id: true, key: true, task: true, space: true, waits_on: true })
    .extend({
      outcome: z.enum(["done", "partly_done", "waiting"]),
    }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type TaskOfferAnswer = z.output<typeof offerTask.answer>;

export const askTaskSponsor = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/ask-sponsor",
  input: taskPath
    .extend({
      task: taskId,
      words: z.string().trim().min(1),
      expected: z.strictObject({ person_id: z.uuid(), agent_id: z.uuid() }),
    })
    .strict(),
  answer: z.object({
    outcome: z.literal("done"),
    waits_on: z.object({ name: z.string() }).nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const verifyTask = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify",
  input: taskPath
    .extend({
      item: verifiedItemKey,
      version: z.number().int().positive(),
      pass: z.boolean(),
      evidence: z.string().optional(),
      note: z.string().optional(),
    })
    .strict(),
  answer: z.object({
    outcome: z.literal("done"),
    task_id: z.string(),
    key: z.string(),
    title: z.string(),
    version: z.number().int().positive(),
    verified_count: z.string(),
    item: resultVerifiedItem,
    removed: z.array(z.string()).optional(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type VerifyTaskResult = z.output<typeof verifyTask.answer>;

const verdictTaskResponse = z.object({
  outcome: z.literal("done"),
  task_id: z.string(),
  key: z.string(),
  title: z.string(),
  version: z.number().int().positive(),
  review: z.enum(taskReviewStates),
  review_words: z.string(),
  review_revision: z.number().int().nonnegative(),
  verdict: taskVerdict,
});

export type VerdictTaskResult = z.output<typeof verdictTaskResponse>;

export const notMeTask = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/not-me",
  input: taskPath.extend({
    decision: z.uuidv7(),
    confirm: z.literal(true).optional(),
    preview: z.array(z.string()).optional(),
  }),
  answer: z.object({
    outcome: z.literal("done"),
    task_id: taskId,
    decision: z.uuidv7(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const acceptTask = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept",
  input: taskPath
    .extend({
      version: z.number().int().positive(),
      review_revision: z.number().int().nonnegative(),
    })
    .strict(),
  answer: verdictTaskResponse,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const returnTask = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/return",
  input: taskPath
    .extend({
      version: z.number().int().positive(),
      reason: z.string(),
      tag: z.enum(taskReturnTags).optional(),
      review_revision: z.number().int().nonnegative(),
    })
    .strict(),
  answer: verdictTaskResponse,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const declineTask = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline",
  input: taskPath
    .extend({
      version: z.number().int().positive(),
      reason: z.enum(taskDeclineReasons),
      of: z.string().optional(),
      review_revision: z.number().int().nonnegative(),
    })
    .strict(),
  answer: verdictTaskResponse,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
