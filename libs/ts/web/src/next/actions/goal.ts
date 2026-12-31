"use server";

import { z } from "zod";
import {
  goalConfirmationPreview,
  type GoalConfirmation,
} from "../../api/goal-confirmation";
import {
  getGoalPage,
  setGoal,
  type GoalRead,
  type SetGoalAnswer,
} from "../../api/goals";
import { targetWrites } from "../../api/inbox-decisions";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import {
  call,
  newIdempotencyKey,
  WebApiError,
  type WebApiFieldError,
} from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const id = z.uuidv7();
const rev = z.number().int().positive();
const goalBase = z.object({
  namespace: z.string().min(1),
  space: z.string().min(1),
  goal: id,
  request: id.optional(),
});
const confirmGoal = {
  ...targetWrites.confirm_goal,
  input: z.union([
    goalBase.strict(),
    goalBase
      .extend({
        revision: rev,
        passes: z.array(z.string()),
        confirm: z.literal(true),
      })
      .strict(),
  ]),
  surface: "goal_page",
} as const;
const notYetGoal = {
  ...targetWrites.not_yet_goal,
  input: goalBase
    .extend({ revision: rev, reason: z.string().trim().min(1) })
    .strict(),
  surface: "goal_page",
} as const;

const target = z.strictObject({ namespace: id, space: id, goal: id });
const checkSnap = z.strictObject({
  id: z.string(),
  state: z.string(),
  wording_version: rev,
});
const previewSchema = target.extend({ request: id.optional() });
const confirmSchema = target.extend({
  request: id.optional(),
  reviewedGoalRevision: rev,
  requestRevision: rev,
  checks: z.array(checkSnap),
  passes: z.array(z.string()),
  idempotencyKey: id,
});
const notYetSchema = target.extend({
  request: id.optional(),
  reason: z.string().trim().min(1),
  reviewedGoalRevision: rev,
  checks: z.array(checkSnap),
  idempotencyKey: id,
});

const problem = (status: number, code: string, messageKey: string) =>
  Object.assign(new WebApiError(status, code, "problem"), { messageKey });
const changed = () =>
  problem(409, "goal.check_changed", "web.goalPages.page.decisionChanged");

function runGoalAction<T>(fn: () => Promise<T>) {
  return answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("goal_page", await readReleasedSurfaces()))
        throw problem(
          403,
          "access.denied",
          "web.goalPages.page.decisionUnavailable",
        );
      return fn();
    },
    { messageKey: "web.goalPages.page.decisionUnavailable" },
  );
}

const sameChecks = (
  expected: readonly z.output<typeof checkSnap>[],
  current: GoalRead["checks"],
) =>
  expected.length === current.length &&
  expected.every((c, i) => {
    const n = current[i];
    return (
      n !== undefined &&
      n.id === c.id &&
      n.state === c.state &&
      n.wording_version === c.wording_version
    );
  });

async function assertUnchanged(
  target: { namespace: string; space: string; goal: string },
  requestId: string | undefined,
  reviewedGoalRevision: number,
  checks: readonly z.output<typeof checkSnap>[],
) {
  const current = await call(getGoalPage, target);
  const pending = requestId
    ? current.waiting.some(
        (item) =>
          "request" in item &&
          item.kind === "achievement" &&
          item.request.id === requestId,
      )
    : current.confirmation !== null &&
      "label" in current.confirmation &&
      !current.waiting.some(
        (item) => "request" in item && item.kind === "achievement",
      );
  if (
    !pending ||
    current.revision !== reviewedGoalRevision ||
    !sameChecks(checks, current.checks)
  )
    throw changed();
}

export async function previewConfirmGoalAction(
  input: z.input<typeof previewSchema>,
): Promise<ActionResult<GoalConfirmation>> {
  const parsed = previewSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  return runGoalAction(async () => {
    try {
      const { request, ...targetFields } = parsed.data;
      await call(
        confirmGoal,
        { ...targetFields, ...(request ? { request } : {}) },
        { idempotencyKey: newIdempotencyKey() },
      );
      throw problem(
        409,
        "goal.state_invalid",
        "web.goalPages.page.decisionChanged",
      );
    } catch (error) {
      if (
        error instanceof WebApiError &&
        error.kind === "problem" &&
        error.status === 422 &&
        error.code === "validation.failed"
      ) {
        const preview = goalConfirmationPreview.safeParse(error.preview);
        if (!preview.success)
          throw new WebApiError(
            422,
            "server.invalid_answer",
            "invalid_answer",
            error.detail,
          );
        return preview.data[0];
      }
      throw error;
    }
  });
}

export async function confirmGoalAction(
  input: z.input<typeof confirmSchema>,
): Promise<ActionResult<{ done: true }>> {
  const parsed = confirmSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  const {
    idempotencyKey,
    reviewedGoalRevision,
    requestRevision,
    checks,
    request,
    ...body
  } = parsed.data;
  return runGoalAction(async () => {
    await assertUnchanged(
      { namespace: body.namespace, space: body.space, goal: body.goal },
      request,
      reviewedGoalRevision,
      checks,
    );
    const res = await call(
      confirmGoal,
      {
        ...body,
        ...(request ? { request } : {}),
        revision: requestRevision,
        confirm: true,
      },
      { idempotencyKey },
    );
    if (res.outcome !== "done")
      throw problem(
        409,
        "goal.state_invalid",
        "web.goalPages.page.decisionChanged",
      );
    return { done: true as const };
  });
}

export async function notYetGoalAction(
  input: z.input<typeof notYetSchema>,
): Promise<ActionResult<{ done: true }>> {
  const parsed = notYetSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, reviewedGoalRevision, checks, request, ...body } =
    parsed.data;
  return runGoalAction(async () => {
    await assertUnchanged(
      { namespace: body.namespace, space: body.space, goal: body.goal },
      request,
      reviewedGoalRevision,
      checks,
    );
    const res = await call(
      notYetGoal,
      {
        ...body,
        ...(request ? { request } : {}),
        revision: reviewedGoalRevision,
      },
      { idempotencyKey },
    );
    if (res.outcome !== "done")
      throw problem(
        409,
        "goal.state_invalid",
        "web.goalPages.page.decisionChanged",
      );
    return { done: true as const };
  });
}

const setGoalActionSchema = z.strictObject({
  namespace: z.uuid(),
  space: z.uuid(),
  idempotencyKey: z.uuidv7(),
  title: z.string().trim().min(1),
  outcome: z.string().trim().min(1),
  due: z.string().regex(/^\d{4}-\d{2}-\d{2}$/u),
  constraints: z.string().trim().min(1).optional(),
  cadence: z.enum(["daily", "weekly", "two_weeks", "monthly"]).optional(),
  checks: z
    .array(
      z.strictObject({
        wording: z.string().trim().min(1).optional(),
        evidence_needed: z.string().trim().min(1).optional(),
        kind: z.enum(["pass_fail", "target", "judgment"]).optional(),
        target: z
          .strictObject({
            name: z.string().trim().min(1),
            unit: z.string().trim().min(1),
            direction: z.enum(["at_least", "at_most"]),
            baseline: z.number(),
            baseline_unit: z.string().trim().min(1).optional(),
            target: z.number(),
          })
          .optional(),
        decider: z.uuid().optional(),
      }),
    )
    .min(1),
  budget: z
    .strictObject({
      amount: z.number().nonnegative(),
      unit: z.string().trim().min(1),
      words: z.string().trim().min(1).optional(),
    })
    .optional(),
  gates: z
    .array(
      z.strictObject({
        wording: z.string().trim().min(1),
        person: z.uuid(),
      }),
    )
    .optional(),
  offer_to: z.uuid().optional(),
});

export type SetGoalActionInput = z.input<typeof setGoalActionSchema>;

export async function setGoalAction(
  input: SetGoalActionInput,
): Promise<ActionResult<SetGoalAnswer> & { fieldErrors?: WebApiFieldError[] }> {
  const parsed = setGoalActionSchema.safeParse(input);
  if (!parsed.success) {
    const fieldErrors: WebApiFieldError[] = parsed.error.issues.map(
      (issue) => ({
        field: issue.path.join("."),
        code: "validation.failed",
        detail: issue.message,
      }),
    );
    return {
      ok: false,
      code: "validation.failed",
      fieldErrors,
    };
  }
  const { idempotencyKey, ...body } = parsed.data;
  return answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("space_pages", await readReleasedSurfaces()))
        throw problem(
          403,
          "access.denied",
          "web.goalPages.list.createUnavailable",
        );
      return call(setGoal, body, { idempotencyKey });
    },
    { messageKey: "web.goalPages.list.createUnavailable" },
  );
}
