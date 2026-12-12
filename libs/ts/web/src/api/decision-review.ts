import { z } from "zod";

import type { Endpoint } from "./endpoint";
import { reviewEvidence } from "./goal-confirmation";

const id = z.uuidv7();
const positive = z.int().positive();
const time = z.iso.datetime();
const lines = z.array(z.string());
const named = z.object({ id, name: z.string() });
const keyed = z.object({ id, key: z.string() });
const vendor = z.object({
  code: z.string().optional(),
  name: z.string(),
  strength: z.enum(["verified", "declared", "self_described"]),
});
const linked = keyed.extend({ short_link: z.string() });

const verifiedOutcome = z.object({
  pass: z.boolean(),
  by: named.extend({ kind: z.enum(["person", "agent"]) }),
  evidence: reviewEvidence.nullable(),
  note: z.string().nullable(),
  at: time,
  independent: z.boolean(),
});
const verified = z.object({
  key: z.string(),
  what: z.string(),
  outcome: z.string(),
  evidence: reviewEvidence.nullable(),
  outcomes: z.array(verifiedOutcome),
  state: z.enum(["failed", "checked", "claimed_pass", "not_run"]),
  checkpoint: id,
});
const resultFile = linked.extend({
  name: z.string(),
  kind: z.string(),
  role: z.enum(["requested", "supporting"]),
  hidden: lines,
});
const taskResult = z.object({
  version: positive,
  headline: z.string(),
  deliverables: z.array(resultFile),
  decisions: z.array(z.object({ text: z.string(), checkpoint: id })),
  verified: z.array(verified),
  open: z.array(
    z.object({
      text: z.string(),
      checkpoint: id,
      passage: reviewEvidence.optional(),
    }),
  ),
  next: z.string(),
  confidence: z.object({
    level: z.enum(["high", "medium", "low"]),
    reason: z.string(),
  }),
});
export const taskReview = z.object({
  agent: named,
  result: taskResult,
  verified_count: z.string(),
  related_tasks: z.array(
    z.object({
      task_id: z.string(),
      key: z.string(),
      title: z.string(),
      review: z.enum([
        "unreviewed",
        "accepted",
        "changes_requested",
        "declined",
      ]),
    }),
  ),
});

const tooLarge = z.object({
  too_large: z.object({ size: z.int().nonnegative(), budget: positive }),
});
const body = z.union([z.string(), tooLarge]);
const entryAfter = z.object({
  path: z.string(),
  name: z.string(),
  summary: z.string(),
  body,
  rule: z.boolean(),
  files: z.array(linked.extend({ name: z.string() })),
});
const knowledgeChange = z.object({
  hash: z.string(),
  entry: entryAfter.nullable(),
  difference: z.union([lines, tooLarge]),
});
export const requestKnowledgeReview = z.object({
  id,
  title: z.string(),
  placement: z.string(),
  effects: lines,
  change: knowledgeChange,
});

const proposer = z.discriminatedUnion("kind", [
  named.extend({ kind: z.literal("agent"), vendor }),
  named.extend({ kind: z.literal("person") }),
  z.object({ kind: z.literal("lorebay") }),
]);
const batchProposal = requestKnowledgeReview
  .extend({
    request: linked,
    entry: linked.extend({ path: z.string() }),
    proposed_by: z.intersection(proposer, z.object({ for: named, at: time })),
    rationale: z.string().nullable(),
    written_for: positive.nullable(),
    state: z.enum([
      "open",
      "approved",
      "declined",
      "withdrawn",
      "dismissed",
      "stale",
    ]),
    out_of_date: z.boolean(),
    rule_change: z.boolean(),
    viewed: z.boolean(),
    similar: lines.optional(),
    change: knowledgeChange.extend({ folder: lines }),
  })
  .refine(
    ({ written_for, out_of_date, similar }) =>
      (!out_of_date || written_for !== null) &&
      (similar === undefined || written_for === null),
  );

export const listKnowledgeProposalBatch = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals",
  input: z.object({
    namespace: z.string(),
    space: z.string(),
    batch: z.string(),
    limit: positive.max(100),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(z.object({ proposals: z.array(batchProposal) })),
    next_cursor: z.string().min(1).nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type KnowledgeReview = z.output<typeof batchProposal>;
export const knowledgeVersion = z.object({ body });

const quoted = z.object({ quoted: z.string(), by: named });
const goalText = z.object({
  parts: z.array(z.union([quoted, z.object({ inferred: z.string() })])),
});
const period = z.enum(["day", "week", "two_weeks", "month"]);
export const goalTerms = z.object({
  version: positive,
  outcome: goalText,
  constraints: goalText.nullable(),
  checks: z
    .array(
      z.object({
        id,
        key: z.string(),
        wording: goalText,
        evidence_needed: z.string(),
      }),
    )
    .min(1),
  deadline: z.iso.date().nullish(),
  period: period.nullish(),
  cadence: z.enum([
    "daily",
    "weekly",
    "monthly",
    "day",
    "week",
    "two_weeks",
    "month",
  ]),
  budget: z
    .object({
      amount: z.number().nonnegative(),
      unit: z.string(),
      words: z.object({ parts: z.tuple([quoted], quoted) }),
    })
    .nullable(),
  gates: z.array(z.object({ id, wording: goalText, person: named })),
});

const termValue = z.union([goalText, z.string(), z.null()]);
export const selectedGoalChange = z.object({
  id,
  title: z.string(),
  proposed_by: z.object({
    agent: named.extend({ vendor }),
    for: named,
    at: time,
  }),
  version: positive,
  rationale: z.string(),
  fields: z.array(
    z.object({
      field: z.string(),
      before: termValue,
      after: termValue,
      tag: z.string().nullable(),
    }),
  ),
  effects: lines,
  preview: z.object({
    health: z
      .enum([
        "off_track",
        "blocked_goal",
        "at_risk",
        "update_missing",
        "on_track",
        "proposed",
      ])
      .nullable(),
    reason: z.string(),
    checks: z.array(
      z.object({
        key: z.string(),
        state: z.enum(["passed", "failed", "claimed_pass", "not_checked"]),
      }),
    ),
  }),
});

export type DecisionReview =
  | { kind: "result"; task: z.output<typeof taskReview> }
  | {
      kind: "knowledge";
      proposals: (KnowledgeReview & {
        complete: boolean;
        previousBody?: string;
      })[];
    }
  | { kind: "goal"; change: z.output<typeof selectedGoalChange> }
  | {
      kind: "goal-terms";
      owner: z.output<typeof named>;
      terms: z.output<typeof goalTerms>;
    };
