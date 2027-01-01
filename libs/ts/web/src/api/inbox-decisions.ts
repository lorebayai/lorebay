import { z } from "zod";

import { goalEdits } from "./decision-review";
import { endpoint, type Endpoint } from "./endpoint";
import { requestHold, reversalTaskId } from "./requests";

const id = z.uuidv7();
const requestRef = z.union([id, z.string().regex(/^R-[1-9][0-9]*$/u)]);
const text = z.string().trim().min(1);
const time = z.iso.datetime({ precision: 3 });
const version = z.int().positive();
const namespace = z.object({ namespace: z.string().min(1) });
const space = namespace.extend({ space: z.string().min(1) });
const task = space.extend({ task: z.string().min(1), version });
const proposal = space.extend({ proposal: id, hash: z.string() });
const approvalEdit = z.strictObject({
  path: z.string().optional(),
  name: z.string().nullable().optional(),
  summary: z.string().optional(),
  content: z.string().optional(),
});
const goal = space.extend({ goal: id, request: id });
const goalConfirmation = goal.partial({ request: true });
const reason = z.string().optional();

export const writeKeyOutcome = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/write-keys/{write_key}/outcome",
  input: namespace.extend({ write_key: id }),
  answer: z.object({
    outcome: z.literal("done"),
    namespace_id: id,
    key: id,
    state: z.enum(["accepted", "not_received", "refused"]),
  }),
  surface: "web_api",
  caller: "web_session",
  noIdempotencyKey: true,
});

export const requestWriteResult = z.looseObject({
  outcome: z.enum(["done", "waiting", "partly_done"]),
  hold: requestHold.nullish(),
  detail: z.string().optional(),
  say: z.string().optional(),
  removed: z.array(z.string()).optional(),
});
export type RequestWriteResult = z.output<typeof requestWriteResult>;
const result = requestWriteResult;

function write<Input extends z.ZodType>(path: string, input: Input) {
  return {
    method: "POST",
    path,
    input,
    answer: result,
    surface: "inbox",
    caller: "web_session",
  } as const satisfies Endpoint<z.ZodType, z.ZodType>;
}

const namespacePath = "/v1/namespaces/{namespace}";
const spacePath = namespacePath + "/spaces/{space}";
const taskPath = spacePath + "/tasks/{task}";
const proposalPath = spacePath + "/knowledge/proposals/{proposal}";
const goalPath = spacePath + "/goals/{goal}";
const request = namespace.extend({
  request: requestRef,
  space: space.shape.space.optional(),
});
const requestVersion = request.extend({ version });
const agent = namespace.extend({ agent: id, space: id });
const answer = z.union([
  requestVersion.extend({ text, held: id.optional() }).strict(),
  requestVersion.extend({ option: z.string(), hold: z.literal(true) }).strict(),
  requestVersion
    .extend({ undo: z.literal(true), held: id.optional() })
    .strict(),
]);
const reversal = request.extend({ decision: id });
const entry = space.extend({ entry: id });
const selector = z.union([
  entry
    .extend({
      version,
      confirm: z.literal(true).optional(),
      preview: z.array(z.string()).optional(),
    })
    .strict(),
  entry
    .extend({
      mark: z.string(),
      confirm: z.literal(true).optional(),
      preview: z.array(z.string()).optional(),
    })
    .strict(),
]);

function requestWrite<Input extends z.ZodType>(tail: string, input: Input) {
  return {
    namespace: write(namespacePath + "/requests/{request}" + tail, input),
    space: write(spacePath + "/requests/{request}" + tail, input),
  };
}

export const requestWrites = {
  answer_request: requestWrite("/answer", answer),
  approve_request: requestWrite(
    "/approve",
    requestVersion.extend({ preview: z.string().optional() }).strict(),
  ),
  decline_request: requestWrite(
    "/decline",
    requestVersion.extend({ reason, held: id.optional() }).strict(),
  ),
  hand_off_request: requestWrite(
    "/hand-off",
    request.extend({ to: id, reason: text }).strict(),
  ),
  reassign_request: requestWrite(
    "/reassign",
    request.extend({ to: id, reason: text }).strict(),
  ),
  ack_request: requestWrite("/ack", request.extend({ by: time }).strict()),
  not_me_request: requestWrite(
    "/not-me",
    z.union([
      reversal.strict(),
      reversal.extend({ hold: z.literal(true) }).strict(),
      reversal.extend({ undo: z.literal(true), held: id.optional() }).strict(),
      reversal
        .extend({
          confirm: z.literal(true),
          preview: z.array(z.unknown()),
          held: id.optional(),
        })
        .strict(),
    ]),
  ),
};

export const targetWrites = {
  accept_task: write(taskPath + "/accept", task.strict()),
  return_task: write(
    taskPath + "/return",
    task
      .extend({
        reason: text,
        tag: z.enum(["incomplete", "needs_evidence", "has_errors"]).optional(),
      })
      .strict(),
  ),
  decline_task: write(
    taskPath + "/decline",
    task
      .extend({
        reason: z.enum(["duplicate", "not_needed", "wrong_approach"]),
        of: z.string().min(1).optional(),
      })
      .strict()
      .refine((value) => (value.reason === "duplicate") === !!value.of),
  ),
  approve_knowledge: write(
    proposalPath + "/approve",
    proposal.extend({ edit: approvalEdit.optional() }).strict(),
  ),
  decline_knowledge: write(
    proposalPath + "/decline",
    proposal
      .extend({
        reason: z
          .enum(["duplicate", "not_true", "wrong_place", "not_needed"])
          .optional(),
        duplicate_of: id.optional(),
        text: z.string().optional(),
      })
      .strict()
      .refine(
        (value) => (value.reason === "duplicate") === !!value.duplicate_of,
      ),
  ),
  dismiss_knowledge: write(
    proposalPath + "/dismiss",
    proposal.omit({ hash: true }).strict(),
  ),
  approve_goal: write(
    goalPath + "/approve",
    goal.extend({ version, ...goalEdits.shape }).strict(),
  ),
  confirm_goal: write(
    goalPath + "/confirm",
    z.union([
      goalConfirmation.strict(),
      goalConfirmation
        .extend({
          revision: version,
          passes: z.array(z.string()),
          confirm: z.literal(true),
        })
        .strict(),
    ]),
  ),
  not_yet_goal: write(
    goalPath + "/not-yet",
    goalConfirmation.extend({ revision: version, reason: text }).strict(),
  ),
  accept_goal: write(goalPath + "/accept", goal.strict()),
  decline_goal: write(
    goalPath + "/decline",
    goal.extend({ version: version.optional(), reason }).strict(),
  ),
  answer_goal: write(
    goalPath + "/answer",
    goal.extend({ answer: text }).strict(),
  ),
  ack_goal: write(goalPath + "/ack", goal.extend({ by: time }).strict()),
  ok_agent: write(namespacePath + "/agents/{agent}/ok", agent.strict()),
  decline_agent: write(
    namespacePath + "/agents/{agent}/decline",
    agent.strict(),
  ),
  not_me_knowledge: write(spacePath + "/knowledge/{entry}/not-me", selector),
  not_me_task: write(
    taskPath + "/not-me",
    z.union([
      space.extend({ task: reversalTaskId, decision: id }).strict(),
      space
        .extend({
          task: reversalTaskId,
          decision: id,
          confirm: z.literal(true),
          preview: z.array(z.string()),
        })
        .strict(),
    ]),
  ),
};

export type InboxWriteResult = z.output<typeof result>;
