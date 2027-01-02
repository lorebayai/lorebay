import { z } from "zod";

import {
  goalText,
  requestClosedGoalChange,
  requestGoalChange,
  requestGoalProposal,
  requestKnowledgeReview,
  stepUpEdit,
  vendor,
} from "./decision-review";
import type { Endpoint } from "./endpoint";

const id = z.uuidv7();
export const reversalTaskId = z
  .string()
  .regex(/^[0-7][0-9a-hjkmnp-tv-z]{25}$/u);
const time = z.iso.datetime({ precision: 3 });
const count = z.int().nonnegative();
const positive = z.int().positive();
const verb = z.enum(["answer", "approve", "review", "decide"]);
const named = z.object({ id, name: z.string() });
const former = z.boolean().optional();
const member = named.extend({ former });
export const knowledgeErasure = z.object({ by: member.optional(), at: time });
const space = z.object({ id, slug: z.string().min(1), name: z.string() });
const keyed = z.object({ id, key: z.string() });
const ref = keyed.extend({ key: z.string().nullable() });
const option = z.object({ id: z.string(), label: z.string() });
const empty = z.strictObject({});

const history = z
  .object({
    id,
    deadline: time,
    server_time: time,
  })
  .refine(
    ({ deadline, server_time }) =>
      Number.isFinite(Date.parse(deadline)) &&
      Number.isFinite(Date.parse(server_time)),
  );
const notMeHold = history.safeExtend({
  kind: z.literal("not_me"),
  decision: id,
  state: z.enum(["held", "settled", "taken_back"]),
});
const pickHold = history.safeExtend({
  kind: z.literal("pick"),
  option,
});
export const decisionChannel = {
  channel: z.string(),
  channel_code: z.string().nullish(),
  channel_values: z.record(z.string(), z.unknown()).optional(),
};

export const requestHold = z.union([
  notMeHold,
  pickHold.safeExtend({
    state: z.enum(["held", "settled", "taken_back"]),
    beaten_by: z.never().optional(),
  }),
  pickHold.safeExtend({
    state: z.literal("beaten"),
    beaten_by: z.object({ by: member, ...decisionChannel, at: time }),
  }),
]);

const reversal = z.union([
  z.object({
    operation: z.literal("not_me_request"),
    request: ref,
    decision: id,
    mode: z.enum(["hold", "preview"]),
  }),
  z.object({
    operation: z.literal("not_me_knowledge"),
    entry: keyed,
    version: positive,
    mark: z.never().optional(),
  }),
  z.object({
    operation: z.literal("not_me_knowledge"),
    entry: keyed,
    version: z.never().optional(),
    mark: z.string(),
  }),
  z.object({
    operation: z.literal("not_me_task"),
    task: z.object({ task_id: reversalTaskId, key: z.string() }),
    decision: id,
    mode: z.literal("preview"),
  }),
]);
export const notMe = z.union([
  z.intersection(reversal, z.object({ state: z.literal("available") })),
  z.intersection(
    reversal,
    z.object({ state: z.literal("voided"), voided_by: named }),
  ),
  z
    .object({
      operation: z.literal("not_me_request"),
      request: ref,
      decision: id,
      mode: z.literal("hold"),
      state: z.literal("held"),
      hold: notMeHold.safeExtend({ state: z.literal("held") }),
    })
    .refine(({ decision, hold }) => decision === hold.decision),
]);
export type NotMe = z.output<typeof notMe>;

const maybePreview = z.array(z.unknown());
const words = z.intersection(
  z.union([
    z.object({
      question: z.string(),
      options: z.array(option.extend({ recommended: z.boolean().optional() })),
      why: z.string().optional(),
      if_no_answer: z.object({ text: z.string(), by: time }).optional(),
      take_option_id: z.string().optional(),
    }),
    z.object({
      action: z.string(),
      values: z.array(z.object({ name: z.string(), value: z.string() })),
      gate: z.string().optional(),
      gate_wording: z.string().optional(),
      file: z
        .object({
          id,
          version_id: id,
          version_number: z.number().int().positive(),
          name: z.string(),
          size_bytes: z.number().int().nonnegative().optional(),
          file_kind: z.string().optional(),
        })
        .optional(),
      preview: maybePreview.optional(),
      server_worded: z.boolean().optional(),
      server_acted: z.boolean().optional(),
    }),
    z.object({
      erased_at: time.optional(),
      proposals: z.array(
        z.object({
          id,
          target: z.object({
            kind: z.string(),
            id: z.string(),
            key: z.string(),
          }),
          difference: z.array(z.string()),
          base_version: positive.optional(),
          removes_rule: z.boolean().optional(),
        }),
      ),
    }),
    z.object({ version: positive, headline: z.string() }),
    z.object({
      checks: z.array(
        z.object({
          key: z.string(),
          wording: goalText,
          evidence: z.array(z.string()),
          source: z.string(),
        }),
      ),
    }),
    z.object({ goal: keyed, ask: z.string() }),
    z.object({ needs: z.string() }),
  ]),
  z.object({ meanwhile: z.string().optional() }),
);
export const requestWords = words;
const version = z.strictObject({ version: positive });
const task = version.extend({ task: z.string() });
const knowledge = z.strictObject({ proposal: id, hash: z.string() });
const goal = z.strictObject({ goal: id });
const goalVersion = version.extend({ goal: id });
const goalRevision = goal.extend({ revision: positive });
const join = z.strictObject({ agent: id, space: id });
const descriptor = z.object({
  label: z.string(),
  required_parts: z.array(
    z.union([z.string(), z.object({ one_of: z.array(z.string()).min(1) })]),
  ),
  requires_step_up: z.boolean(),
  channel_limit: z.enum(["ordinary", "step_up_or_web", "step_up_page"]),
});
const operations = {
  answer_request: version,
  approve_request: version.extend({ preview: z.string().optional() }),
  decline_request: version,
  accept_task: task,
  return_task: task,
  decline_task: task,
  approve_knowledge: knowledge,
  decline_knowledge: knowledge,
  dismiss_knowledge: knowledge.omit({ hash: true }),
  approve_goal: goalVersion,
  confirm_goal: goalRevision,
  not_yet_goal: goal,
  accept_goal: goal,
  decline_goal: z.union([goalVersion, goal]),
  answer_goal: goal,
  ack_goal: goal,
  hand_off_request: empty,
  reassign_request: empty,
  ack_request: empty,
  ok_agent: join,
  decline_agent: join,
} as const;

export type InboxOperation = keyof typeof operations;
const decision = descriptor
  .extend({
    operation: z.string(),
    bound: z.record(z.string(), z.unknown()),
  })
  .superRefine(({ operation, bound }, context) => {
    if (
      Object.hasOwn(operations, operation) &&
      !operations[operation as InboxOperation].safeParse(bound).success
    )
      context.addIssue({
        code: "custom",
        path: ["bound"],
        message: "Invalid decision binding",
      });
  });
export type InboxDecision = z.output<typeof decision>;

export function requiresInboxHandoff(decision: InboxDecision) {
  return decision.requires_step_up || decision.channel_limit === "step_up_page";
}

export const requestRelay = z.object({
  agent: named,
  sponsor: named,
  vendor: z.object({
    code: z.string().optional(),
    name: z.string(),
    strength: z.enum(["verified", "declared", "self_described"]),
  }),
  sign_in: z.object({
    id,
    tool: z.object({ name: z.string(), version: z.string().nullable() }),
  }),
  quote: z.string().nullable(),
  mapped_option: option.nullable(),
  attribution: z.string().nullable(),
});
export type RequestRelay = z.output<typeof requestRelay>;

export const proposalDecisionFields = {
  ...decisionChannel,
  channel: decisionChannel.channel.nullish(),
  relayed: z
    .object({
      ...decisionChannel,
      relay: requestRelay,
      not_me: notMe.nullish(),
    })
    .nullish(),
};

const resolution = z.object({
  by: named.nullable(),
  resolved_at: time,
  ...decisionChannel,
  decision: z.string(),
  outcome: z.string(),
  outcome_bare: z.boolean().optional(),
  outcome_names_take_back: z.boolean().optional(),
  result_decline_detail: z.string().optional(),
  drops_goal: z.boolean().optional(),
  edited: z.boolean().optional(),
  version: positive,
  bound: z.record(z.string(), z.unknown()),
  relay: requestRelay.nullable(),
  not_me: notMe.nullable(),
});
const previewOnly = notMe.refine(
  (target) =>
    target.operation === "not_me_request" && target.mode === "preview",
);
export const asker = z.discriminatedUnion("kind", [
  z.object({
    kind: z.literal("person"),
    id,
    name: z.string().optional(),
    former,
  }),
  named.extend({
    kind: z.literal("agent"),
    sponsor: member,
    vendor: vendor.optional(),
  }),
]);
const handOff = z.object({
  kind: z.enum(["hand_off", "reassigned", "passed_on"]),
  from: member.nullable(),
  to: member.nullable(),
  by: member.nullable(),
  reason: z.string(),
  reason_code: z.string().nullish(),
  reason_values: z.record(z.string(), z.unknown()).nullish(),
  at: time,
  not_me: previewOnly.nullable(),
});
const takenBackDecisions = z
  .array(z.object({ id, outcome: z.string(), voided_by: named }))
  .optional();
const row = ref.extend({
  kind: z.string().min(1),
  verb,
  short_link: z.string().nullable().default(null),
  space: space.nullable(),
  asker,
  waits_on: member.nullable(),
  target: z
    .object({
      id: z.string().min(1),
      key: z.string().nullable(),
      kind: z.string(),
      title: z.string(),
      path: z.string().optional(),
      version: positive,
    })
    .nullable(),
  task: z
    .object({
      task_id: z.string(),
      key: z.string(),
      state: z.string().optional(),
      title: z.string().optional(),
    })
    .nullable(),
  asked_at: time,
  due: time.nullable(),
  blocking: z.boolean(),
  taken_back_decisions: takenBackDecisions,
  holds_up: z.array(z.object({ id: z.string().min(1), key: z.string() })),
  words: words.nullable(),
  already_holds: z.string().nullable(),
  fold: z.object({ id: z.string().min(1), count: positive }).nullable(),
  agent_open_count: positive.nullable(),
  hold: requestHold.nullable(),
  acknowledged: z
    .object({ by: time, relayed: z.boolean(), not_me: previewOnly.nullable() })
    .nullable(),
  hand_offs: z.array(handOff),
  held_space_detail: z.string().nullable(),
  receipts: z.object({
    picked_up_at: time.nullable(),
    addressed: keyed.nullable(),
  }),
  requested_by: z.string(),
  requester_agent_name: z.string().nullable(),
  proposals: z.array(z.unknown()),
});
export const requestDecision = decision;
const open = row.extend({
  state: z.literal("open"),
  resolution: z.null(),
  decisions: z.array(decision),
});
const resolved = row.extend({
  state: z.literal("resolved"),
  resolution: resolution.nullable(),
  decisions: z.tuple([]),
});
const withdrawn = row.extend({
  state: z.literal("withdrawn"),
  resolution: z.null(),
  decisions: z.tuple([]),
  reason: z.string().nullable().optional(),
  reason_code: z.string().nullable().optional(),
  cause: z.string().nullable().optional(),
  decided_at: time.nullable().optional(),
  decided_by: z.string().nullable().optional(),
});
const stale = withdrawn.extend({ state: z.literal("stale") });
const closedRow = z.union([resolved, withdrawn]);
const requestRow = z.discriminatedUnion("state", [
  open,
  resolved,
  withdrawn,
  stale,
]);

/** Leaves out a row the Inbox can't read, so the rest of its list still loads. */
const readable = <Row extends z.ZodType>(row: Row, max?: number) => {
  const rows = z.array(
    row.nullable().catch(({ issues }) => {
      console.warn(
        "The Inbox left out a request it can't read:",
        issues.map((issue) => issue.path?.join(".")),
      );
      return null;
    }),
  );
  return (max ? rows.max(max) : rows).transform((items) =>
    items.filter((item) => item !== null),
  );
};

const input = z.object({
  namespace: z.string().min(1),
  view: z.literal("waiting").optional(),
  limit: positive.max(100).optional(),
  cursor: z.string().min(1).optional(),
  space: z.string().min(1).optional(),
  kind: z.string().min(1).optional(),
  agent: id.optional(),
  order: z.enum(["due", "oldest", "space", "kind"]).optional(),
});
const counts = z.record(z.string(), count);

/** A counts projection for the frame, including servers that return only space counts. */
export const listRequests = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/requests",
  input,
  answer: z.object({ counts, head: z.object({ total: count }).optional() }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const head = z
  .object({
    total: count,
    blocking: count,
    oldest_asked_at: time.nullable(),
    by_verb: z.object({
      answer: count,
      approve: count,
      review: count,
      decide: count,
    }),
  })
  .refine(
    ({ total, blocking, oldest_asked_at, by_verb }) =>
      blocking <= total &&
      (oldest_asked_at === null) === (total === 0) &&
      Object.values(by_verb).reduce((sum, value) => sum + value, 0) === total,
  );
const waiting = z.object({
  server_time: time,
  head,
  items: readable(open, 100),
  also_decide_count: count,
  counts,
  next_cursor: z.string().min(1).nullable(),
});
export const listWaitingFirst = {
  ...listRequests,
  input: input.extend({
    view: z.literal("waiting"),
    cursor: z.never().optional(),
  }),
  answer: waiting.extend({
    also_decide: readable(open, 100),
    resolved: readable(closedRow),
    resolved_today_count: count.optional(),
  }),
  surface: "inbox",
} as const;

export const listWaitingNext = {
  ...listWaitingFirst,
  input: input.extend({
    view: z.literal("waiting"),
    cursor: z.string().min(1),
  }),
  answer: waiting.extend({
    also_decide: z.never().optional(),
    resolved: z.never().optional(),
  }),
} as const;

export const listAlsoDecide = {
  ...listRequests,
  input: input.extend({
    view: z.literal("also_decide"),
    cursor: z.string().min(1).optional(),
  }),
  answer: waiting.pick({
    server_time: true,
    items: true,
    next_cursor: true,
  }),
  surface: "inbox",
} as const;

const relayedDecisionTarget = z.object({
  kind: z.enum(["entry", "goal", "task"]),
  id: z.string().min(1),
  key: z.string(),
  title: z.string(),
  short_link: z.string().nullable(),
  version: positive.nullable(),
});
const relayedDecisionItem = z.object({
  id,
  operation: z.string(),
  request_kind: z.string().nullable(),
  space,
  request: z
    .object({ id, key: z.string(), short_link: z.string().nullable() })
    .nullable(),
  asker: asker.nullable(),
  target: relayedDecisionTarget.nullable(),
  outcome: z.string(),
  ...decisionChannel,
  relay: requestRelay,
  decided_at: time,
  not_me: notMe.nullable(),
  not_me_command: z.string().nullable(),
});
export type RelayedDecisionItem = z.output<typeof relayedDecisionItem>;

const relayedDecisionsPage = z.object({
  server_time: time,
  total: count,
  items: readable(relayedDecisionItem, 100),
  next_cursor: z.string().min(1).nullable(),
});
export type RelayedDecisionsPage = z.output<typeof relayedDecisionsPage>;

export const listRelayedDecisions = {
  ...listRequests,
  input: input.omit({ order: true }).extend({
    view: z.literal("relayed"),
  }),
  answer: relayedDecisionsPage,
  surface: "inbox",
} as const;

// One unreadable row fails the read, so a count of a space's requests is never short.
export const listSpaceRequestRows = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests",
  input: z.object({
    namespace: z.string().min(1),
    space: z.string().min(1),
    status: z.literal("pending"),
    limit: positive.max(100),
    cursor: z.string().min(1).optional(),
  }),
  answer: z.object({
    items: z.array(open),
    next_cursor: z.string().min(1).nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const position = z.object({
  position: z.string().min(1),
  shown_at: time.optional(),
  decided_at: time.optional(),
});
export const listInboxRequests = {
  ...listRequests,
  input: input.omit({ cursor: true, kind: true }).extend({
    view: z.literal("inbox"),
    limit: positive.max(100).optional(),
    order: z.enum(["newest", "oldest"]).optional(),
    after: z.string().min(1).optional(),
    as_of: time.optional(),
  }),
  answer: z.object({
    as_of: time,
    items: readable(z.intersection(requestRow, position), 100),
    next_cursor: z.string().min(1).nullable(),
  }),
  surface: "inbox",
} as const;

const detailWords = z
  .intersection(
    z.union([
      z.object({
        erased_at: time.optional(),
        proposals: z.array(
          z.union([
            requestKnowledgeReview,
            requestGoalChange,
            requestClosedGoalChange,
            requestGoalProposal,
          ]),
        ),
      }),
      words,
    ]),
    z.object({ meanwhile: z.string().optional() }),
  )
  .nullable();
const detailRow = z.discriminatedUnion("state", [
  open.extend({ words: detailWords }),
  resolved.extend({ words: detailWords }),
  withdrawn.extend({ words: detailWords }),
  stale.extend({ words: detailWords }),
]);
const details = z.object({
  deciders: z.array(named).optional(),
  agent_join: z.object({ state: z.string() }).optional(),
});
const inboxDetail = z.intersection(detailRow, details);
/** A withdrawn or stale request answers its state and no record. */
const closedRequest = z.object({ state: z.enum(["stale", "withdrawn"]) });
export const getInboxRequest = {
  ...listRequests,
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
  input: z.object({
    namespace: z.string(),
    space: z.string(),
    request: id,
    inbox: z.literal(true).optional(),
  }),
  answer: z.union([inboxDetail, closedRequest]),
  surface: "inbox",
} as const;

export const getInboxNamespaceRequest = {
  ...getInboxRequest,
  path: "/v1/namespaces/{namespace}/requests/{request}",
  input: getInboxRequest.input.omit({ space: true }),
} as const;

export type InboxRequestDetail = z.output<typeof inboxDetail>;

export type InboxRequest = InboxRequestDetail;

const personRef = z.object({ id: z.string(), name: z.string() });
const requestTarget = z.object({
  kind: z.string(),
  id: z.string(),
  key: z.string().nullable(),
  path: z.string().default(""),
  title: z.string(),
  version: positive.nullable(),
});
const requestAssignment = z.object({
  from: member.nullable(),
  to: member.nullable(),
  cause: z.string(),
  at: time,
});
export const requestDetailResolution = resolution.extend({
  by: personRef.extend({ former }).nullable(),
});

const stepUpOpener = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("cli") }),
  z.object({ kind: z.literal("tool"), name: z.string() }),
]);

const stepUpDecision = requestDecision.extend({
  fresh_sign_in: z.boolean(),
});

const requestStepUp = z.object({
  decisions: z.array(stepUpDecision),
  opener: stepUpOpener.nullable(),
  edit: stepUpEdit.nullish(),
});

const requestKnowledgeProposal = z.object({
  ...proposalDecisionFields,
  erased: knowledgeErasure.optional(),
  taken_back_by: z.string().optional(),
  id: z.string(),
  action: z.enum(["create", "change", "delete"]),
  status: z.enum([
    "approved",
    "dismissed",
    "pending",
    "rejected",
    "resolved",
    "stale",
    "withdrawn",
  ]),
  target: requestTarget,
  revision: z.number().int(),
  hash: z.string(),
  requested_by: z.string(),
  requester_agent_id: z.string().nullable(),
  requester_agent_name: z.string().nullable(),
  reviser_agent_id: z.string().nullable(),
  reviser_agent_name: z.string().nullable(),
  revised_by: z.string().nullable(),
  revised_at: time.nullable(),
  outdated: z.boolean().nullable().optional(),
  new_name: z.string().nullable(),
  proposed_title: z.string(),
  clear_name: z.boolean(),
  new_path: z.string().nullable(),
  new_summary: z.string().nullable(),
  new_content: z.string().optional(),
  rule_change: z.boolean(),
  new_rule: z.boolean().nullable(),
  base_version: z.number().int().nullable(),
  rationale: z.string().nullable(),
  base_name: z.string().nullable(),
  base_name_explicit: z.boolean(),
  base_path: z.string().nullable(),
  decided_by: z.string().nullable(),
  decided_by_former: former,
  decided_at: time.nullable(),
  approval_mark: z.string().optional(),
  edited: z.boolean().optional(),
  reject_reason: z.string().nullable(),
  decline_reason: z
    .enum(["duplicate", "not_needed", "not_true", "wrong_place"])
    .nullable(),
  decline_duplicate_of: z
    .object({ id: z.string(), key: z.string(), path: z.string() })
    .nullable(),
  decisions: z.array(requestDecision),
  created_at: time,
});

export type RequestKnowledgeProposal = z.output<
  typeof requestKnowledgeProposal
>;

export const inboxKnowledgeProposal = requestKnowledgeProposal.pick({
  erased: true,
  id: true,
  taken_back_by: true,
  action: true,
  status: true,
  target: true,
  proposed_title: true,
  decided_by: true,
  decided_at: true,
  edited: true,
  reject_reason: true,
  channel: true,
  channel_code: true,
  channel_values: true,
  relayed: true,
});
export const inboxKnowledgeProposals = z.array(inboxKnowledgeProposal);

export function approvedRemovals(row: {
  state: string;
  proposals: readonly unknown[];
}) {
  if (row.state !== "resolved") return [];
  const parsed = inboxKnowledgeProposals.safeParse(row.proposals);
  if (!parsed.success) return [];
  return parsed.data.filter(
    (proposal) =>
      proposal.action === "delete" &&
      proposal.status === "approved" &&
      !proposal.taken_back_by,
  );
}

export const requestDetail = z.object({
  id: z.string(),
  key: z.string().nullable(),
  short_link: z.string().nullable().optional(),
  status: z.enum([
    "approved",
    "dismissed",
    "pending",
    "rejected",
    "resolved",
    "stale",
    "withdrawn",
  ]),
  kind: z.string().min(1),
  verb: z.string(),
  blocking: z.boolean(),
  requested_by: z.string(),
  requester_agent_id: z.string().nullable(),
  requester_agent_name: z.string().nullable(),
  asker: asker.optional(),
  waits_on: member.nullable(),
  created_at: time,
  target: requestTarget.nullable(),
  words: detailWords,
  already_holds: z.string().nullable(),
  hold: requestHold.nullable(),
  receipts: z
    .object({
      picked_up_at: time.nullable(),
      addressed: z.unknown().nullable(),
    })
    .nullable(),
  resolution: requestDetailResolution.nullable(),
  taken_back_decisions: takenBackDecisions,
  decisions: z.array(requestDecision),
  step_up: requestStepUp.optional(),
  space: z
    .object({ id: z.string(), slug: z.string().min(1), name: z.string() })
    .nullable(),
  task: z
    .object({
      task_id: z.string(),
      key: z.string(),
      state: z.string().optional(),
      title: z.string().optional(),
    })
    .nullable(),
  cause: z.string().nullable(),
  reason: z.string().nullable(),
  agent_join: z.object({ state: z.string() }).optional(),
  agent_open_count: count.nullable(),
  from_task_key: z.string().nullable(),
  decided_by: z.string().nullable(),
  decided_at: time.nullable(),
  proposals: z.array(requestKnowledgeProposal),
  assignments: z.array(requestAssignment),
  hand_offs: z.array(handOff).optional(),
});

export type PersonRequestDetail = z.output<typeof requestDetail>;

const requestRef = z.union([id, z.string().regex(/^R-[1-9][0-9]*$/u)]);
const requestReadInput = z.object({
  namespace: z.string().min(1),
  space: z.string().min(1),
  request: requestRef,
});

export const getPersonRequest = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
  input: requestReadInput,
  answer: requestDetail,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getNamespacePersonRequest = {
  ...getPersonRequest,
  path: "/v1/namespaces/{namespace}/requests/{request}",
  input: requestReadInput.omit({ space: true }),
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

/** A read that records its person's opening, once, under `opening`. */
export const openPersonRequest = {
  ...getNamespacePersonRequest,
  input: z.object({ namespace: z.string(), request: id, opening: z.uuid() }),
  answer: z.unknown(),
  surface: "opened_signal",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const createStepUp = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/step-ups",
  input: z.union([
    z.object({
      namespace: z.string().min(1),
      request: z.string().min(1),
      decision: z.literal("approve"),
      proposal: z.string().min(1),
      hash: z.string().min(1),
      password: z.string().min(1).optional(),
    }),
    z.object({
      namespace: z.string().min(1),
      request: z.string().min(1),
      decision: z.literal("approve"),
      version: z.int().positive(),
      edit_hash: z.string().min(1).optional(),
      password: z.string().min(1).optional(),
    }),
    z.object({
      namespace: z.string().min(1),
      request: z.string().min(1),
      decision: z.literal("confirm"),
      password: z.string().min(1).optional(),
    }),
    z.object({
      namespace: z.string().min(1),
      space: z.string().min(1),
      goal: z.string().min(1),
      decision: z.literal("confirm"),
      password: z.string().min(1).optional(),
    }),
    z.object({
      namespace: z.string().min(1),
      request: z.string().min(1),
      decision: z.literal("approve"),
      password: z.string().min(1).optional(),
    }),
  ]),
  answer: z
    .object({
      outcome: z.literal("done"),
      id: z.string(),
      decision: z.string(),
      request: z.string().optional(),
      goal: z.string().optional(),
      expires_at: z.iso.datetime({ offset: true }),
    })
    .refine(
      ({ request, goal }) => (request === undefined) !== (goal === undefined),
    ),
  surface: "step_up",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
