import { z } from "zod";

import type { Endpoint } from "./endpoint";
import {
  changedFiles,
  knowledgeProposalReview,
  vendor,
} from "./decision-review";
import { fileAdderSchema, uploadStoreAnswerSchema } from "./files";
import { targetWrites } from "./inbox-decisions";
import {
  asker,
  knowledgeErasure,
  notMe,
  proposalDecisionFields,
  requestDetailResolution,
} from "./requests";

const time = z.iso.datetime({ precision: 3 });

const scope = z.object({
  namespace: z.string(),
  space: z.string(),
});

const paging = z.object({
  limit: z.number().int().min(1).max(100).optional(),
  cursor: z.string().optional(),
});

function page<Item extends z.ZodType>(item: Item) {
  return z.object({
    items: z.array(item),
    next_cursor: z.string().nullable(),
  });
}

const listItem = z.object({
  id: z.string().optional(),
  path: z.string(),
  name: z.string(),
  key: z.string().optional(),
  short_link: z.string().nullable().optional(),
  summary: z.string().optional(),
  snippet: z.string().optional(),
});

const versionKind = z.enum(["content", "deletion"]);

const named = z.object({
  id: z.string(),
  name: z.string(),
  former: z.boolean().optional(),
});

const knowledgePutBack = z.object({
  change: z.enum(["restored", "taken_back"]),
  version: z.number().int().positive(),
  from_version: z.number().int().positive(),
  by: named,
  at: time,
  line: z.string().optional(),
});

const knowledgeMarkRelayAgent = z.object({
  id: z.string(),
  name: z.string(),
  vendor: vendor.optional(),
});

export const knowledgeMarkSummary = z.object({
  by: named,
  at: time,
  own_party_mark: z.string().optional(),
  relayed_by: knowledgeMarkRelayAgent.optional(),
  not_me: notMe.optional(),
});

export const knowledgeFlag = z.object({
  flag: z.string(),
  count: z.number().int().nonnegative().optional(),
  label: z.string(),
});

export const agentReads = z.object({
  reads: z.number().int().nonnegative(),
  tasks: z.number().int().nonnegative(),
  days: z.number().int().nonnegative(),
});

/** Who wrote a version, who approved it and how. */
export const knowledgeProvenance = z.object({
  written_by: z
    .object({
      person: named,
      agent: named.extend({ vendor: vendor.optional() }).nullable(),
    })
    .nullable(),
  approved_by: named.nullable(),
  edited_by: named.nullish(),
  at: time,
  channel: z.string().nullable(),
  channel_code: z.string().nullable(),
  channel_values: z.record(z.string(), z.unknown()),
  mark: z.string().nullable(),
  marked_up_to_date: knowledgeMarkSummary.optional(),
  put_back: knowledgePutBack.optional(),
  removed_by: named.optional(),
});

const knowledgeEntryFile = z.object({
  id: z.string(),
  key: z.string(),
  name: z.string(),
  short_link: z.string().nullable(),
  attached_by: fileAdderSchema,
  attached_at: time,
});

export type KnowledgeEntryFile = z.output<typeof knowledgeEntryFile>;

const knowledgeEntry = z.object({
  rule: z.boolean(),
  files: z.array(knowledgeEntryFile).default([]),
  rule_notice: z.string().optional(),
  not_kept_notice: z.string().optional(),
  moved_notice: z.string().optional(),
  id: z.string(),
  key: z.string(),
  short_link: z.string().nullable().optional(),
  path: z.string(),
  name: z.string(),
  version: z.number().int().positive().nullable(),
  kind: versionKind.nullable(),
  state: z.enum(["proposed", "in_force", "change_waiting", "removed"]),
  summary: z.string().nullable(),
  content: z.string().nullable(),
  provenance: knowledgeProvenance.nullable(),
  removed: z.object({ by: named, at: time }).nullable().optional(),
  linked_from: z.array(z.string()).optional(),
  flags: z.array(knowledgeFlag).optional(),
  review_date: z.string().optional(),
  can_mark: z.boolean().optional(),
  agent_reads: agentReads.optional(),
});

const takenBackVersion = z.object({
  version: z.number().int().positive(),
  by: named,
  line: z.string().optional(),
});

const historyVersion = z.object({
  rule: z.boolean(),
  version: z.number().int().positive(),
  kind: versionKind,
  erased: z
    .object({ by: z.object({ name: z.string() }).optional(), at: z.string() })
    .optional(),
  provenance: knowledgeProvenance,
  request_key: z.string().nullable(),
  not_me: notMe.nullable(),
  taken_back: takenBackVersion.optional(),
});

const submitted = z.object({
  outcome: z.literal("done"),
  requests: z
    .array(
      z.object({
        key: z.string().nullable(),
        proposal_ids: z.array(z.string()),
        removed: z.array(z.string()).default([]),
        say: z.string().optional(),
      }),
    )
    .min(1),
});

export const knowledgeWrite = z.union([
  submitted,
  knowledgeEntry.extend({
    outcome: z.literal("done"),
    removed_text: z.array(z.string()).default([]),
  }),
]);

const meta = { surface: "web_api", caller: "web_session" } as const;

const proposalLink = z.object({
  id: z.string(),
  key: z.string(),
  short_link: z.string().nullable(),
});
const proposalGroup = z.object({
  kind: z.enum(["batch", "folder"]),
  section: z.enum(["waiting_on_you", "also_decide", "own_party"]),
  title: z.string(),
  request: proposalLink.optional(),
  proposals: z.array(knowledgeProposalReview),
});

export const listKnowledgeProposals = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals",
  input: scope.extend(paging.shape).extend({
    batch: z.string().optional(),
    include_held_edits: z.boolean().optional(),
  }),
  answer: page(proposalGroup).extend({
    hidden_rules: z.number().int().nonnegative(),
  }),
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const listKnowledge = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
  input: scope.extend(paging.shape).extend({
    prefix: z.string().optional(),
    keyword: z.string().optional(),
    q: z.string().optional(),
    folder: z.string().optional(),
  }),
  answer: page(listItem),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const readKnowledge = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}",
  input: scope.extend({
    entry: z.string(),
    r: z.number().int().positive().optional(),
  }),
  answer: knowledgeEntry,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const listKnowledgeRules = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/rules",
  input: scope.extend({ limit: paging.shape.limit }),
  answer: z.object({
    usage: z.object({
      count: z.number().int().nonnegative(),
      share: z.number().int().nonnegative(),
    }),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const readKnowledgeHistory = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}/history",
  input: scope.extend(paging.shape).extend({
    entry: z.string(),
  }),
  answer: page(historyVersion),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

// A new file is named here; its bytes follow, and their report lands the write.
const newFile = z.object({
  name: z.string(),
  size: z.number().int().positive().optional(),
  content: z.literal("").optional(),
  encoding: z.literal("utf-8").optional(),
});
const knowledgeStores = z.object({
  outcome: z.literal("done"),
  stores: z.tuple([uploadStoreAnswerSchema.omit({ task_id: true })]),
});

export const writeKnowledge = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
  input: scope.extend({
    path: z.string(),
    name: z.string().optional(),
    summary: z.string(),
    content: z.string(),
    files: z.array(newFile).optional(),
  }),
  answer: z.union([knowledgeStores, knowledgeWrite]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const editKnowledge = {
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}",
  input: scope.extend({
    entry: z.string(),
    version: z.number().int().positive(),
    name: z.string().nullable().optional(),
    summary: z.string().optional(),
    content: z.string().optional(),
    /** The attached files after this edit: kept ones by ID, new ones by name; absent keeps them all. */
    files: z.array(z.union([z.string(), newFile])).optional(),
  }),
  answer: z.union([knowledgeStores, knowledgeWrite]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const reportKnowledgeUpload = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
  queryInput: true,
  input: scope.extend({
    file: z.string(),
    store: z.string(),
    sent: z.number().int().nonnegative(),
  }),
  answer: knowledgeWrite,
  surface: "web_uploads",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const nullableStr = z.string().nullable();
const requestStatus = z.enum([
  "approved",
  "dismissed",
  "pending",
  "rejected",
  "resolved",
  "stale",
  "withdrawn",
]);
const declineReason = z.enum([
  "duplicate",
  "not_needed",
  "not_true",
  "wrong_place",
]);
const requestRef = z.object({
  kind: z.string(),
  id: z.string(),
  key: nullableStr,
  path: z.string().default(""),
  title: z.string(),
  version: z.number().int().nullable(),
});
const entryVersion = scope.extend({
  entry: z.string(),
  version: z.number().int().positive(),
});

export const moveKnowledge = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}/move",
  input: entryVersion.extend({ to: z.string() }),
  answer: knowledgeWrite,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
export const restoreKnowledge = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}/restore",
  input: entryVersion.extend({ from: z.number().int().positive() }),
  answer: knowledgeWrite,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
export const removeKnowledge = {
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry+}",
  queryInput: true,
  input: entryVersion,
  answer: knowledgeWrite,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
export const proposeKnowledge = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/propose",
  input: scope.extend({
    proposals: z
      .array(
        z.object({
          action: z.enum(["create", "change", "delete"]),
          version: z.number().int().positive().optional(),
          rationale: z.string().optional(),
          target_path: z.string().optional(),
          target_key: z.string().optional(),
          path: z.string().optional(),
          name: nullableStr.optional(),
          summary: z.string().optional(),
          content: z.string().optional(),
          rule: z.boolean().optional(),
        }),
      )
      .min(1),
  }),
  answer: submitted,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const opList = z.array(z.object({ operation: z.string() }));
const knowledgeProposal = z.object({
  ...proposalDecisionFields,
  erased: knowledgeErasure.optional(),
  edited: z.boolean().optional(),
  taken_back_by: z.string().optional(),
  id: z.string(),
  action: z.enum(["create", "change", "delete"]),
  status: requestStatus,
  target: requestRef,
  revision: z.number().int(),
  hash: z.string(),
  requested_by: z.string(),
  requester_agent_id: nullableStr.optional(),
  requester_agent_name: nullableStr,
  revised_at: time.nullable().optional(),
  outdated: z.boolean().nullable().optional(),
  new_name: nullableStr,
  proposed_title: z.string(),
  clear_name: z.boolean().optional(),
  new_path: nullableStr,
  new_summary: nullableStr,
  new_content: z.string().optional(),
  rule_change: z.boolean().optional(),
  new_rule: z.boolean().nullable().optional(),
  base_version: z.number().int().nullable(),
  rationale: nullableStr,
  base_name: nullableStr,
  base_name_explicit: z.boolean(),
  base_path: nullableStr,
  decided_by: nullableStr,
  decided_at: time.nullable(),
  reject_reason: nullableStr.optional(),
  decline_reason: declineReason.nullable(),
  decline_duplicate_of: z
    .object({ id: z.string(), key: z.string(), path: z.string() })
    .nullable()
    .optional(),
  decisions: opList,
  created_at: time,
  attached: changedFiles,
  removed: changedFiles,
});

const spaceRequest = z.object({
  id: z.string(),
  key: nullableStr,
  short_link: z.string().nullable().default(null),
  kind: z.string(),
  status: requestStatus,
  cause: nullableStr.optional(),
  reason: nullableStr.optional(),
  requested_by: z.string(),
  requester_agent_name: nullableStr,
  asker,
  waits_on: z.object({ id: z.string(), name: z.string() }).nullable(),
  target: requestRef.nullable(),
  task: z
    .object({ task_id: z.string(), key: z.string() })
    .nullable()
    .optional(),
  proposals: z.array(knowledgeProposal),
  decisions: opList,
  created_at: time,
  words: z
    .looseObject({
      note: z.string().optional(),
      erased_at: time.optional(),
      proposals: z
        .array(z.object({ id: z.string(), difference: z.array(z.string()) }))
        .optional(),
    })
    .nullish(),
});
const spaceRequestDetail = spaceRequest.extend({
  from_task_key: nullableStr.optional(),
  decided_by: nullableStr,
  decided_at: time.nullable(),
  resolution: requestDetailResolution.nullish(),
});

export const listKnowledgeRequests = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests",
  input: scope
    .extend(paging.shape)
    .extend({ status: z.string().optional(), keyword: z.string().optional() }),
  answer: page(spaceRequest),
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
export const getKnowledgeRequest = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
  input: scope.extend({ request: z.string() }),
  answer: spaceRequestDetail,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const knowledgeDecisionResult = z.looseObject({
  outcome: z.enum(["done", "waiting"]),
  waiting_on: z.string().optional(),
  request_id: z.string().optional(),
  detail: z.string().optional(),
  destination: z.string().nullish(),
  removed: z.array(z.string()).optional(),
  applied: z
    .object({
      entry_id: z.string(),
      version_id: z.string(),
      version: z.number().int().positive(),
      edited: z.boolean(),
      edited_by: named.optional(),
    })
    .optional(),
});
export const approveKnowledge = {
  method: "POST",
  path: targetWrites.approve_knowledge.path,
  input: targetWrites.approve_knowledge.input,
  answer: knowledgeDecisionResult,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
export const declineKnowledge = {
  method: "POST",
  path: targetWrites.decline_knowledge.path,
  input: targetWrites.decline_knowledge.input,
  answer: knowledgeDecisionResult,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const dismissKnowledge = {
  method: "POST",
  path: targetWrites.dismiss_knowledge.path,
  input: targetWrites.dismiss_knowledge.input,
  answer: knowledgeDecisionResult,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const notMeKnowledge = {
  method: "POST",
  path: targetWrites.not_me_knowledge.path,
  input: targetWrites.not_me_knowledge.input,
  answer: z.looseObject({
    outcome: z.literal("done"),
    entry: knowledgeEntry,
  }),
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const withdrawKnowledgeProposal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw",
  input: scope.extend({ request: z.string(), proposal: z.string() }),
  answer: z.looseObject({}),
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const upToDateExtraEntry = z.object({
  entry: z.string().min(1),
  version: z.number().int().positive(),
});

export const upToDateKnowledge = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/up-to-date",
  input: scope.extend({
    entry: z.string().min(1),
    version: z.number().int().positive(),
    entries: z.array(upToDateExtraEntry).optional(),
  }),
  answer: z.object({
    outcome: z.enum(["done", "partly_done"]),
    namespace_id: z.string(),
    entries: z.array(
      knowledgeEntry.extend({
        cleared: z.array(z.string()),
      }),
    ),
    refused: z.array(
      z.object({
        index: z.number().int().nonnegative(),
        entry_id: z.string().optional(),
        code: z.string(),
        message: z.string(),
      }),
    ),
  }),
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const reviewDateKnowledge = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/review-date",
  input: scope.extend({
    entry: z.string().min(1),
    on: z
      .string()
      .regex(/^\d{4}-\d{2}-\d{2}$/u)
      .nullable(),
  }),
  answer: knowledgeEntry.extend({
    outcome: z.literal("done"),
    namespace_id: z.string(),
  }),
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const eraseBody = scope.extend({
  confirm: z.boolean(),
  name: z.string().optional(),
  confirmation: z.string().optional(),
});
const eraseAnswer = z.object({
  outcome: z.literal("done"),
  notice: z.string().optional(),
});

export const eraseKnowledge = {
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
  input: eraseBody.extend({ entry: z.uuid() }),
  answer: eraseAnswer,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const eraseKnowledgeVersion = {
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/versions/{version}",
  input: eraseBody.extend({
    entry: z.uuid(),
    // Caller path substitution requires string parameters.
    version: z.string().regex(/^[1-9]\d*$/u),
  }),
  answer: eraseAnswer,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const eraseKnowledgeProposal = {
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/text",
  input: eraseBody.extend({ proposal: z.uuid() }),
  answer: eraseAnswer,
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const knowledgeFlagCodes = [
  "change_waiting",
  "broken_link",
  "review_date_passed",
  "changed_since_marked_up_to_date",
  "orphaned",
  "unused",
] as const;

export const knowledgeHealthCounts = z.object({
  change_waiting: z.number().int().nonnegative(),
  broken_link: z.number().int().nonnegative(),
  review_date_passed: z.number().int().nonnegative(),
  changed_since_marked_up_to_date: z.number().int().nonnegative().optional(),
  orphaned: z.number().int().nonnegative().optional(),
  unused: z.number().int().nonnegative().optional(),
});

export const knowledgeHealthFolder = z.object({
  path: z.string(),
  name: z.string(),
  entries: z.number().int().nonnegative(),
  counts: knowledgeHealthCounts,
});

const knowledgeProposalWaitBucket = z.object({
  label: z.string(),
  count: z.number().int().nonnegative(),
});

const knowledgeProposalWaits = z.object({
  total: z.number().int().nonnegative(),
  oldest_at: time.nullable(),
  buckets: z.array(knowledgeProposalWaitBucket),
  line: z.string().nullable(),
});

export const knowledgeHealthItem = z.object({
  id: z.string(),
  key: z.string(),
  path: z.string(),
  name: z.string(),
  short_link: z.string().nullable(),
  rule: z.boolean(),
  version: z.number().int().positive(),
  changed_at: time,
  review_date: z.string().nullable(),
  marked_up_to_date: knowledgeMarkSummary.nullable(),
  can_mark: z.boolean(),
  agent_reads: agentReads,
  flags: z.array(knowledgeFlag),
});

export const getKnowledgeHealth = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/health",
  input: scope.extend(paging.shape).extend({
    flag: z.enum(knowledgeFlagCodes).optional(),
    folder: z.string().optional(),
  }),
  answer: page(knowledgeHealthItem).extend({
    namespace_id: z.string(),
    space_id: z.string(),
    entries: z.number().int().nonnegative(),
    flagged: z.number().int().nonnegative(),
    counts: knowledgeHealthCounts,
    folders: z.array(knowledgeHealthFolder),
    waits: knowledgeProposalWaits,
  }),
  ...meta,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type KnowledgeListItem = z.output<typeof listItem>;
export type KnowledgeFlagCode = (typeof knowledgeFlagCodes)[number];
export type KnowledgeHealthCounts = z.output<typeof knowledgeHealthCounts>;
export type KnowledgeHealthFolder = z.output<typeof knowledgeHealthFolder>;
export type KnowledgeHealthItem = z.output<typeof knowledgeHealthItem>;
export type KnowledgeHealth = z.output<typeof getKnowledgeHealth.answer>;
export type KnowledgeFlag = z.output<typeof knowledgeFlag>;
export type AgentReads = z.output<typeof agentReads>;
export type KnowledgeMarkSummary = z.output<typeof knowledgeMarkSummary>;
export type KnowledgeProvenance = z.output<typeof knowledgeProvenance>;
export type KnowledgeEntry = z.output<typeof knowledgeEntry>;
export type UpToDateKnowledgeResult = z.output<typeof upToDateKnowledge.answer>;
export type ReviewDateKnowledgeResult = z.output<
  typeof reviewDateKnowledge.answer
>;
export type KnowledgeVersionItem = z.output<typeof historyVersion>;
export type KnowledgeWriteResult = z.output<typeof knowledgeWrite>;
export type SpaceRequest = z.output<typeof spaceRequest>;
export type SpaceRequestDetail = z.output<typeof spaceRequestDetail>;
export type KnowledgeProposalItem = z.output<typeof knowledgeProposal>;
export type KnowledgeDeclineReason = z.output<typeof declineReason>;
