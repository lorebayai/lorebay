"use server";

import { z } from "zod";
import {
  goalConfirmationPreview,
  type GoalConfirmation,
} from "../../api/goal-confirmation";
import { getGoalPage, type GoalRead } from "../../api/goals";
import { targetWrites } from "../../api/inbox-decisions";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const confirmGoal = {
  ...targetWrites.confirm_goal,
  surface: "goal_page",
} as const;
const notYetGoal = {
  ...targetWrites.not_yet_goal,
  surface: "goal_page",
} as const;

const id = z.uuidv7();
const rev = z.number().int().positive();
const target = z.strictObject({ namespace: id, space: id, goal: id });
const checkSnap = z.strictObject({
  id: z.string(),
  state: z.string(),
  wording_version: rev,
});
const previewSchema = target.extend({ request: id });
const confirmSchema = target.extend({
  request: id,
  reviewedGoalRevision: rev,
  requestRevision: rev,
  checks: z.array(checkSnap),
  passes: z.array(z.string()),
  idempotencyKey: id,
});
const notYetSchema = target.extend({
  request: id,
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
  requestId: string,
  reviewedGoalRevision: number,
  checks: readonly z.output<typeof checkSnap>[],
) {
  const current = await call(getGoalPage, target);
  const pending = current.waiting.some(
    (item) =>
      "request" in item &&
      item.kind === "achievement" &&
      item.request.id === requestId,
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
      await call(confirmGoal, parsed.data, {
        idempotencyKey: newIdempotencyKey(),
      });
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
    ...body
  } = parsed.data;
  return runGoalAction(async () => {
    await assertUnchanged(
      { namespace: body.namespace, space: body.space, goal: body.goal },
      body.request,
      reviewedGoalRevision,
      checks,
    );
    const res = await call(
      confirmGoal,
      { ...body, revision: requestRevision, confirm: true },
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
  const { idempotencyKey, reviewedGoalRevision, checks, ...body } = parsed.data;
  return runGoalAction(async () => {
    await assertUnchanged(
      { namespace: body.namespace, space: body.space, goal: body.goal },
      body.request,
      reviewedGoalRevision,
      checks,
    );
    const res = await call(
      notYetGoal,
      { ...body, revision: reviewedGoalRevision },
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
