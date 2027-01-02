import { z } from "zod";
import { goalEdits, goalText, stepUpEditReview } from "./decision-review";
import { endpoint, type Endpoint } from "./endpoint";
import { uploadStoreAnswerSchema } from "./files";
import { checksPassed } from "./objects";
import { requestDetail } from "./requests";
import { taskResult, taskStates, taskSummary } from "./tasks";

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
    token: person.nullish(),
    vendor: z.string().nullable(),
    sponsor: person.nullable(),
  }),
  evidence: z
    .object({
      link: z.string().nullable(),
      note: z.string().nullable(),
      file: z
        .object({
          id: z.string(),
          key: z.string(),
          name: z.string(),
          short_link: z.string().nullable(),
          removed: z.string().nullable(),
        })
        .nullable(),
      by: person,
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
      id: z.string(),
      name: z.string(),
      in_place: z.object({ by: person, words: z.string() }).nullable(),
    })
    .nullable(),
  state: z.string(),
  state_line: z.string(),
  state_finding: z.string().nullable(),
  reset: z.string().nullable(),
  findings: z.array(goalFinding),
});

const standingWindow = {
  number: z.number().int().positive(),
  starts_at: time,
  due_at: time,
  zone: z.string(),
};
const goalStanding = z.object({
  period: z.string(),
  current: z.object(standingWindow).nullable(),
  periods: z.array(
    z.object({
      ...standingWindow,
      result: z.enum(["held", "failed", "update_missing"]),
      spend: z.string(),
    }),
  ),
  burn_rate: z.string().nullable(),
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
    bounds: z.object({ words: z.string(), stop_route: z.string() }).nullish(),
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
  standing: goalStanding.nullish(),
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

export function hasGoalBackedWait(goal: GoalRead): boolean {
  return (
    goal.confirmation !== null &&
    "label" in goal.confirmation &&
    !goal.waiting.some(
      (wait) => "request" in wait && wait.kind === "achievement",
    )
  );
}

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

const chapterHeading = z.object({
  number: z.number().int().positive(),
  name: z.string(),
  state: z.enum(["live", "closed"]),
  dates: z.string(),
  starts_at: time,
  due_at: time,
  ended_at: time.nullable(),
  plan_change: z.string(),
  spend: z.array(amount),
  has_failure: z.boolean(),
});

const goalHistory = z.object({
  id: z.uuid(),
  key: z.string(),
  items: z.array(
    chapterHeading.extend({
      events: z.array(
        z.object({
          id: z.uuid(),
          kind: z.string(),
          chapter: z.number().int().positive(),
          at: time,
          by: z.string(),
          words: z.string(),
        }),
      ),
    }),
  ),
  next_cursor: z.string().nullable(),
});

export type GoalHistory = z.output<typeof goalHistory>;

export const getGoalHistory = {
  ...getGoalPage,
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/history",
  input: getGoalPage.input.extend({
    chapter: z.string().optional(),
    limit: z.string().optional(),
    cursor: z.string().optional(),
  }),
  answer: goalHistory,
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const chapter = chapterHeading.extend({
  count: z.number(),
  checks: z.array(goalCheck),
  tasks: z.object({ done: z.number(), failed: z.number(), open: z.number() }),
});

const outlineRequest = requestDetail.pick({
  id: true,
  key: true,
  status: true,
  kind: true,
  words: true,
  target: true,
  task: true,
  requested_by: true,
  requester_agent_name: true,
  asker: true,
  waits_on: true,
  created_at: true,
});
const outlineItem = z.object({
  id: z.string(),
  chapter: z.number().int(),
  at: time,
});
const event = <K extends string, T extends z.ZodType>(kind: K, record: T) =>
  outlineItem.extend({ kind: z.literal(kind), record });
const outlineObject = z.union([
  event(
    "round",
    z.object({
      number: z.number(),
      headline: z.string(),
      by: z.string(),
      decisions: z.record(
        z.string(),
        z.object({ choice: z.string(), reason: z.string().nullable() }),
      ),
    }),
  ),
  event("finding", goalFinding.extend({ check: z.string() })),
  outlineItem.extend({ kind: z.literal("plan_revision") }),
  event(
    "update",
    z.object({
      by: z.string(),
      report: z.object({ headline: z.string().nullable() }),
    }),
  ),
  event("request", outlineRequest.pick({ status: true })),
  event("outcome", outlineRequest),
  event(
    "result",
    z.object({
      task_key: z.string(),
      by: z.string(),
      result: taskResult.pick({ headline: true }),
    }),
  ),
  event(
    "task",
    taskSummary.pick({
      task_id: true,
      key: true,
      title: true,
      state: true,
      person: true,
      waiting_request: true,
      state_reason: true,
      latest_checkpoint: true,
    }),
  ),
  outlineItem.extend({
    kind: z.string().transform(() => "event" as const),
    record: z.object({ kind: z.string(), by: z.string(), words: z.string() }),
  }),
]);

const goalPlan = z.object({
  number: z.number(),
  base: z.number(),
  reason: z.string(),
  round_cap: z.number().nullable(),
  done_count: z.number(),
  total_count: z.number(),
  discovered_count: z.number(),
  progress_words: z.string(),
  milestones: z.array(z.object({ key: z.string(), name: z.string() })),
  items: z.array(
    z.object({
      task_id: z.string(),
      key: z.string(),
      title: z.string(),
      brief: z.string().nullable(),
      milestone: z.string().nullable(),
      done: z.boolean(),
      state: z.enum(taskStates),
      follows_up: z.object({ task_id: z.string() }).nullable(),
      follows_up_words: z.string().nullable(),
      serves: z.array(z.object({ id: z.string() })),
    }),
  ),
});

const goalOutline = z.object({
  id: z.string(),
  header: z
    .object({
      goal: goalRead,
      plan: goalPlan.nullable(),
      requests: z.array(outlineRequest),
    })
    .optional(),
  chapters: z.array(chapter),
  objects: z.array(outlineObject),
  next_cursor: z.string().nullable(),
});

export type GoalOutline = z.output<typeof goalOutline>;

export const getGoalOutline = {
  ...getGoalPage,
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/outline",
  input: getGoalPage.input.extend({
    order: z.enum(["oldest", "newest"]),
    limit: z.string(),
    chapter: z.string().optional(),
    cursor: z.string().optional(),
  }),
  answer: goalOutline,
  surface: "live_view",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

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
  standing: goalStanding.nullish(),
});
export type GoalSummary = z.output<typeof goalSummarySchema>;

export const listGoalsPage = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals",
  input: z.object({
    namespace: z.string().min(1),
    space: z.string().min(1),
    order: z.enum(["health", "deadline"]).optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(goalSummarySchema),
    next_cursor: z.string().nullable(),
    empty: z.string().nullable(),
    can_set: z.boolean(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const setGoalInput = z.strictObject({
  namespace: z.string().min(1),
  space: z.string().min(1),
  title: z.string(),
  outcome: z.string(),
  constraints: z.string().optional(),
  due: z.string().optional(),
  period: z.enum(["day", "week", "two_weeks", "month"]).optional(),
  cadence: z.enum(["daily", "weekly", "two_weeks", "monthly"]).optional(),
  checks: z
    .array(
      z.strictObject({
        wording: z.string().trim().min(1),
        evidence_needed: z.string().trim().min(1).optional(),
      }),
    )
    .min(1),
  budget: z
    .strictObject({
      amount: z.number().nonnegative(),
      unit: z.string().trim().min(1),
    })
    .optional(),
  gates: z
    .array(z.strictObject({ wording: z.string(), person: z.uuid() }))
    .optional(),
  offer_to: z.uuid().optional(),
});

export const setGoal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals",
  input: setGoalInput,
  answer: z.object({
    outcome: z.enum(["done", "partly_done", "waiting"]),
    id: z.uuid(),
    key: z.string(),
    space: z.object({ id: z.uuid(), slug: z.string() }),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type SetGoalAnswer = z.output<typeof setGoal.answer>;

const goalScope = z.strictObject({
  namespace: z.string().min(1),
  space: z.string().min(1),
});

export const makeGoalStanding = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/make-standing",
  input: goalScope.extend({
    goal: z.string(),
    period: setGoalInput.shape.period.unwrap(),
  }),
  answer: setGoal.answer,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
const findingDone = z.object({ outcome: z.literal("done") });

export const recordFinding = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/checks/{check}/findings",
  input: goalScope.extend({
    goal: z.string(),
    check: z.string(),
    wording_version: z.number().int().positive(),
    verdict: z.enum(["pass", "fail"]).optional(),
    reading: z.strictObject({ value: z.number(), unit: z.string() }).optional(),
    evidence: z.string().optional(),
    note: z.string().optional(),
    file: z
      .strictObject({
        name: z.string().min(1),
        size: z.number().int().nonnegative(),
      })
      .optional(),
  }),
  // A store also says `done`, so it is matched first by its open state.
  answer: z.union([
    uploadStoreAnswerSchema.omit({ task_id: true }),
    findingDone,
  ]),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const reportFindingUpload = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
  queryInput: true,
  input: goalScope.extend({
    file: z.string(),
    store: z.string(),
    sent: z.number().int().nonnegative(),
  }),
  answer: findingDone,
  surface: "web_uploads",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const goalEditReview = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/edit-review",
  input: z.object({
    namespace: z.string().min(1),
    space: z.string().min(1),
    goal: z.string().min(1),
    request: z.string().min(1),
    version: z.number().int().positive(),
    ...goalEdits.shape,
  }),
  answer: stepUpEditReview,
  noIdempotencyKey: true,
  surface: "web_api",
  caller: "web_session",
});

export const goalWriteAnswer = z.object({
  outcome: z.enum(["done", "partly_done", "waiting"]),
  id: z.uuid(),
  key: z.string(),
  revision: z.number().int().positive(),
  terms: z.object({ version: z.number().int().positive() }),
});
export type GoalWriteAnswer = z.output<typeof goalWriteAnswer>;

export const goalCheckChangeInput = z.strictObject({
  check: z.string().min(1).optional(),
  wording: z.string().optional(),
  evidence_needed: z.string().nullable().optional(),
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
  decider: z.string().min(1).optional(),
});
export type GoalCheckChangeInput = z.output<typeof goalCheckChangeInput>;

export const changeGoalInput = goalScope.extend({
  goal: z.string().min(1),
  version: z.number().int().positive(),
  title: z.string().optional(),
  outcome: z.string().optional(),
  constraints: z.string().nullable().optional(),
  due: z.string().optional(),
  cadence: z.enum(["daily", "weekly", "two_weeks", "monthly"]).optional(),
  budget: z
    .strictObject({
      amount: z.number().nonnegative(),
      unit: z.string().trim().min(1),
    })
    .nullable()
    .optional(),
  checks: z.array(goalCheckChangeInput).optional(),
  remove: z.array(z.string().min(1)).optional(),
});
export type ChangeGoalInput = z.output<typeof changeGoalInput>;

export const changeGoal = {
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}",
  input: changeGoalInput,
  answer: goalWriteAnswer,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const dropPreviewEffects = z.object({
  canceled_tasks: z.number().int().nonnegative(),
  told_tasks: z.number().int().nonnegative(),
  withdrawn_requests: z.number().int().nonnegative(),
  released_agent: z.string().nullable(),
});
export type DropPreviewEffects = z.output<typeof dropPreviewEffects>;

export const dropGoal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop",
  input: goalScope.extend({
    goal: z.string().min(1),
    reason: z.string().optional(),
    confirm: z.boolean(),
    revision: z.number().int().positive().optional(),
  }),
  answer: goalWriteAnswer,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const reopenGoal = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen",
  queryInput: true,
  input: goalScope.extend({ goal: z.string().min(1) }),
  answer: goalWriteAnswer,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const goalDoneCondition = z.object({
  id: z.uuid(),
  key: z.string(),
  short_link: z.string(),
  terms_version: z.number().int().positive(),
  text: z.string(),
});
export type GoalDoneCondition = z.output<typeof goalDoneCondition>;

export const getGoalDoneCondition = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/done-condition",
  input: goalScope.extend({ goal: z.string().min(1) }),
  answer: goalDoneCondition,
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
