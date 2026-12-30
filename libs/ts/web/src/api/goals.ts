import { z } from "zod";
import { goalText } from "./decision-review";
import type { Endpoint } from "./endpoint";

const id = z.uuidv7();
const time = z.iso.datetime();
const person = z.object({ id: z.string(), name: z.string() });
const agent = z.object({
  id: z.string(),
  name: z.string(),
  vendor: z.string(),
});
const amount = z.object({ amount: z.number(), unit: z.string() });
const healthValue = z.enum([
  "at_risk",
  "blocked_goal",
  "off_track",
  "on_track",
  "proposed",
  "update_missing",
]);
const reqRead = <T extends z.ZodType>(s: T) =>
  z.union([s, z.object({ say: z.string(), address: z.string() })]);

const goalWaiting = z.object({
  request: z.object({ id: z.string(), key: z.string() }),
  kind: z.string(),
  waits_on: z.object({ id: z.string() }),
});

const goalFinding = z.object({
  source: z.object({
    by: person,
    vendor: z.string().nullable(),
    sponsor: person.nullable(),
  }),
  evidence: z
    .object({
      link: z.string().nullable(),
      note: z.string().nullable(),
      file: z
        .object({
          name: z.string(),
          short_link: z.string().nullable(),
          removed: z.string().nullable(),
        })
        .nullable(),
    })
    .nullable(),
  recorded_at: time,
  words: z.string(),
});

const goalCheck = z.object({
  id: z.string(),
  key: z.string(),
  wording: goalText,
  wording_version: z.number().int().positive(),
  evidence_needed: goalText.nullable(),
  decider: z.object({ name: z.string() }).nullable(),
  state: z.string(),
  state_line: z.string(),
  reset: z.string().nullable(),
  findings: z.array(goalFinding),
});

export const goalRead = z.object({
  id: z.string(),
  key: z.string(),
  short_link: z.string(),
  space: z.object({ id: z.string(), slug: z.string() }),
  title: z.string(),
  state: z.enum(["achieved", "active", "declined", "dropped", "proposed"]),
  kind: z.enum(["finite", "standing"]),
  owner: person,
  terms: z.object({
    outcome: goalText,
    constraints: goalText.nullable(),
    deadline: z.string().nullable(),
    period: z.string().nullable(),
    cadence: z.string(),
    gates: z.array(z.object({ id: z.string(), wording: goalText, person })),
  }),
  health: z.object({
    health: healthValue.nullable(),
    reason: z.string(),
    fired: z.array(z.object({ reason: z.string() })),
  }),
  pursuer: z.object({ agent, sponsor: person }).nullable(),
  spend: z.object({ budget: amount.nullable(), total: amount.nullable() }),
  proposed: reqRead(z.object({ by: z.object({ agent, person }) })).nullable(),
  waiting: z.array(reqRead(goalWaiting)),
  finished: z.object({ at: time, by: person, words: z.string() }).nullable(),
  created_at: time,
  revision: z.number().int().positive(),
  checks: z.array(goalCheck),
  no_agent: z
    .object({
      line: z.string(),
      prompt: z
        .object({ words: z.string(), short_link: z.string() })
        .nullable(),
      needs_connect: z.boolean(),
      read_only: z.array(z.string()),
    })
    .nullable(),
  work: z.object({
    results: z.array(
      z.object({ key: z.string(), title: z.string(), review: z.string() }),
    ),
  }),
  latest_update: z
    .object({
      at: time,
      headline: z.string(),
      health: healthValue,
      words: z.string(),
      next_update_due: time.nullable(),
    })
    .nullable(),
  doing_now: z.object({ headline: z.string(), age: z.string() }).nullable(),
});

export type GoalRead = z.output<typeof goalRead>;
export type GoalReadCheck = z.output<typeof goalCheck>;
export type GoalReadWaiting = z.output<typeof goalWaiting>;

const writeResult = z.looseObject({
  outcome: z.enum(["done", "waiting", "partly_done"]),
});
const scope = z.object({
  namespace: z.string().min(1),
  space: z.string().min(1),
  goal: z.string().min(1),
});
const target = z.object({ namespace: id, space: id, goal: id });

export const getGoalPage = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}",
  input: scope,
  answer: goalRead,
  surface: "goal_page",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const confirmGoal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/confirm",
  input: z.union([
    target.extend({ request: id }).strict(),
    target
      .extend({
        request: id,
        revision: z.number().int().positive(),
        passes: z.array(z.string()),
        confirm: z.literal(true),
      })
      .strict(),
  ]),
  answer: writeResult,
  surface: "goal_page",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const notYetGoal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/not-yet",
  input: target
    .extend({ request: id, reason: z.string().trim().min(1) })
    .strict(),
  answer: writeResult,
  surface: "goal_page",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
