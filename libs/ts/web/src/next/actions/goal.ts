"use server";

import { z } from "zod";
import {
  goalConfirmationPreview,
  type GoalConfirmation,
} from "../../api/goal-confirmation";
import {
  confirmGoal,
  getGoalPage,
  notYetGoal,
  type GoalRead,
} from "../../api/goals";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const id = z.uuidv7();
const rev = z.number().int().positive();
const target = z.strictObject({ namespace: id, space: id, goal: id });
const checkSnap = z.strictObject({
  id: z.string(),
  state: z.string(),
  wording_version: rev,
});
const previewSchema = target.extend({ request: id, revision: rev });
const confirmSchema = target.extend({
  request: id,
  revision: rev,
  passes: z.array(z.string()),
  idempotencyKey: id,
});
const notYetSchema = target.extend({
  request: id,
  reason: z.string().trim().min(1),
  revision: rev,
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
      if (!isReleased("goal_page", await readReleasedSurfaces())) {
        throw problem(
          403,
          "access.denied",
          "web.goalPages.page.decisionUnavailable",
        );
      }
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

export async function previewConfirmGoalAction(
  input: z.input<typeof previewSchema>,
): Promise<ActionResult<GoalConfirmation>> {
  const parsed = previewSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  const { revision, ...body } = parsed.data;
  return runGoalAction(async () => {
    try {
      await call(confirmGoal, body, { idempotencyKey: newIdempotencyKey() });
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
        if (preview.data[0].revision !== revision) throw changed();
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
  const { idempotencyKey, ...body } = parsed.data;
  return runGoalAction(async () => {
    const res = await call(
      confirmGoal,
      { ...body, confirm: true },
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
  const { idempotencyKey, revision, checks, ...body } = parsed.data;
  return runGoalAction(async () => {
    const current = await call(getGoalPage, {
      namespace: body.namespace,
      space: body.space,
      goal: body.goal,
    });
    if (current.revision !== revision || !sameChecks(checks, current.checks))
      throw changed();
    const res = await call(notYetGoal, body, { idempotencyKey });
    if (res.outcome !== "done")
      throw problem(
        409,
        "goal.state_invalid",
        "web.goalPages.page.decisionChanged",
      );
    return { done: true as const };
  });
}
