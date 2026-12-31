import { z } from "zod";
import { goalText } from "./decision-review";
import type { Endpoint } from "./endpoint";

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
  id: z.string(),
  wording_version: z.number().int().positive(),
  independent: z.boolean(),
  verdict: z.enum(["passed", "failed"]),
  reading: z
    .object({ value: z.number(), unit: z.string(), meets_target: z.boolean() })
    .nullable(),
  sets_state: z.boolean(),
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
  target: z
    .object({
      name: z.string(),
      unit: z.string(),
      direction: z.enum(["at_least", "at_most"]),
      baseline: z.number(),
      target: z.number(),
    })
    .nullable(),
  decider: z
    .object({
      name: z.string(),
      in_place: z.object({ by: person, words: z.string() }).nullable(),
    })
    .nullable(),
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
    version: z.number().int().positive(),
    outcome: goalText,
    constraints: goalText.nullable(),
    deadline: z.string().nullable(),
    period: z.string().nullable(),
    cadence: z.string(),
    budget: amount.extend({ words: goalText }).nullable(),
    gates: z.array(z.object({ id: z.string(), wording: goalText, person })),
    made: z.object({ by: person, at: time, channel: z.string() }),
  }),
  health: z.object({
    health: healthValue.nullable(),
    reason: z.string(),
    fired: z.array(z.object({ reason: z.string() })),
  }),
  pursuer: z.object({ agent, sponsor: person }).nullable(),
  spend: z.object({
    words: z.string(),
    budget: amount.extend({ words: goalText }).nullable(),
    total: amount.nullable(),
    other_units: z.array(amount.extend({ words: z.string() })),
    figures: z.array(amount.extend({ words: z.string(), by: person })),
    coverage: z.boolean().nullable(),
    stopped: z.array(z.object({ words: z.string() })),
  }),
  proposed: reqRead(
    z.object({
      by: z.object({ agent, person }),
      at: time,
      version: z.number().int().positive(),
      not_started: z.string().nullable(),
    }),
  ).nullable(),
  waiting: z.array(reqRead(goalWaiting)),
  confirmation: z
    .union([
      z.object({ label: z.string() }),
      z.object({
        not_yet: z.object({ reason: z.string(), at: time, words: z.string() }),
      }),
    ])
    .nullable(),
  finished: z
    .object({
      at: time,
      by: person,
      reason: z.string().nullable(),
      words: z.string(),
    })
    .nullable(),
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
    counts: z.object({
      planned: z.number().int().nonnegative(),
      working: z.number().int().nonnegative(),
      waiting: z.number().int().nonnegative(),
      done: z.number().int().nonnegative(),
      failed: z.number().int().nonnegative(),
      canceled: z.number().int().nonnegative(),
    }),
    questions: z.array(
      reqRead(z.object({ id: z.string(), key: z.string(), title: z.string() })),
    ),
    results: z.array(
      z.object({ key: z.string(), title: z.string(), review: z.string() }),
    ),
  }),
  latest_update: z
    .object({
      at: time,
      headline: z.string(),
      health: healthValue,
      agent,
      sponsor: person,
      plan: z.string().nullable(),
      verified: z.array(z.object({ check: z.string(), text: z.string() })),
      remaining: z.string().nullable(),
      next: z.string().nullable(),
      done: z.boolean(),
      stopped: z.string().nullable(),
      next_update_due: time.nullable(),
      words: z.string(),
    })
    .nullable(),
  doing_now: z.object({ headline: z.string(), age: z.string() }).nullable(),
});

export type GoalRead = z.output<typeof goalRead>;
export type GoalReadCheck = z.output<typeof goalCheck>;
export type GoalReadWaiting = z.output<typeof goalWaiting>;

export const getGoalPage = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}",
  input: z.object({
    namespace: z.string().min(1),
    space: z.string().min(1),
    goal: z.string().min(1),
  }),
  answer: goalRead,
  surface: "goal_page",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const checksPassed = z.string().transform((value, ctx) => {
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

export const goalSummarySchema = z.object({
  id: z.uuid(),
  key: z.string(),
  short_link: z.string(),
  space: z.object({ id: z.uuid(), slug: z.string() }),
  title: z.string(),
  state: z.enum(["achieved", "active", "declined", "dropped", "proposed"]),
  kind: z.enum(["finite", "standing"]),
  owner: z.object({ id: z.uuid(), name: z.string() }),
  health: z.object({ health: healthValue.nullable(), reason: z.string() }),
  checks_passed: checksPassed,
  pursuer: z.object({ agent, sponsor: person }).nullable(),
  update_age: z.string().nullable(),
  confirmation: z
    .union([
      z.object({ label: z.string() }),
      z.object({
        not_yet: z.object({ reason: z.string(), at: time, words: z.string() }),
      }),
    ])
    .nullable(),
  finished: z.object({ at: time }).nullable(),
});
export type GoalSummary = z.output<typeof goalSummarySchema>;

export const goalPageAnswer = z.object({
  items: z.array(goalSummarySchema),
  next_cursor: z.string().nullable(),
  empty: z.string().nullable(),
  can_set: z.boolean(),
});
export type GoalPageAnswer = z.output<typeof goalPageAnswer>;

export const listGoalsPage = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals",
  input: z.object({
    namespace: z.string().min(1),
    space: z.string().min(1),
    view: z
      .enum(["active", "waiting", "mine", "repeating", "finished"])
      .optional(),
    state: z.string().optional(),
    health: z.string().optional(),
    owner: z.string().optional(),
    pursuer: z.string().optional(),
    order: z.enum(["health", "deadline"]).optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: goalPageAnswer,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const setGoalCheckInput = z.strictObject({
  wording: z.string().optional(),
  evidence_needed: z.string().optional(),
  kind: z.enum(["pass_fail", "target", "judgment"]).optional(),
  target: z
    .strictObject({
      name: z.string(),
      unit: z.string(),
      direction: z.enum(["at_least", "at_most"]),
      baseline: z.number(),
      baseline_unit: z.string().optional(),
      target: z.number(),
    })
    .optional(),
  decider: z.uuid().optional(),
});

export const setGoalInput = z.strictObject({
  namespace: z.string().min(1),
  space: z.string().min(1),
  title: z.string(),
  outcome: z.string(),
  constraints: z.string().optional(),
  due: z.string(),
  cadence: z.enum(["daily", "weekly", "two_weeks", "monthly"]).optional(),
  checks: z.array(setGoalCheckInput).min(1),
  budget: z
    .strictObject({
      amount: z.number().nonnegative(),
      unit: z.string().trim().min(1),
      words: z.string().optional(),
    })
    .optional(),
  gates: z
    .array(z.strictObject({ wording: z.string(), person: z.uuid() }))
    .optional(),
  offer_to: z.uuid().optional(),
});

export const setGoalAnswer = z.object({
  outcome: z.enum(["done", "partly_done", "waiting"]),
  id: z.uuid(),
  key: z.string(),
  space: z.object({ id: z.uuid(), slug: z.string() }),
});
export type SetGoalAnswer = z.output<typeof setGoalAnswer>;

export const setGoal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals",
  input: setGoalInput,
  answer: setGoalAnswer,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
