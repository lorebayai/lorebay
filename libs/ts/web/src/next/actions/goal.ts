"use server";

import { z } from "zod";
import {
  goalConfirmationPreview,
  type GoalConfirmation,
} from "../../api/goal-confirmation";
import {
  changeGoal,
  changeGoalInput,
  dropGoal,
  dropPreviewEffects,
  getGoalDoneCondition,
  getGoalHistory,
  getGoalPage,
  goalCheckChangeInput,
  makeGoalStanding,
  recordFinding,
  reopenGoal,
  reportFindingUpload,
  setGoal,
  setGoalInput,
  type DropPreviewEffects,
  type GoalDoneCondition,
  type GoalRead,
  type GoalWriteAnswer,
  type SetGoalAnswer,
} from "../../api/goals";
import { targetWrites } from "../../api/inbox-decisions";
import type { Surface } from "../../api/discovery";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import {
  call,
  newIdempotencyKey,
  WebApiError,
  type WebApiFieldError,
} from "../../server/caller";
import { getConfig } from "../../server/config";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const id = z.uuidv7();
const historyInput = z.strictObject({
  namespace: z.uuid(),
  space: z.uuid(),
  goal: z.uuid(),
  cursor: z.string().min(1),
});

export async function readGoalHistoryPageAction(
  input: z.input<typeof historyInput>,
) {
  return answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("goal_page", await readReleasedSurfaces()))
        throw new WebApiError(404, "not_found.generic", "problem");
      const query = historyInput.safeParse(input);
      if (!query.success)
        throw new WebApiError(422, "validation.failed", "problem");
      return call(getGoalHistory, {
        ...query.data,
        limit: String(getConfig().lists.rows),
      });
    },
    { messageKey: "web.goalPages.history.loadFailed" },
  );
}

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

const makeStandingSchema = target.extend({
  period: makeGoalStanding.input.shape.period,
  idempotencyKey: id,
});

export async function makeGoalStandingAction(
  input: z.input<typeof makeStandingSchema>,
): Promise<ActionResult<{ done: true }>> {
  const parsed = makeStandingSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = parsed.data;
  return runGoalAction(async () => {
    await call(makeGoalStanding, body, { idempotencyKey });
    return { done: true as const };
  });
}

const setGoalActionSchema = setGoalInput.extend({
  namespace: z.uuid(),
  space: z.uuid(),
  idempotencyKey: z.uuidv7(),
  title: z.string().trim().min(1),
  outcome: z.string().trim().min(1),
  due: z
    .string()
    .regex(/^\d{4}-\d{2}-\d{2}$/u)
    .optional(),
});

export type SetGoalActionInput = z.input<typeof setGoalActionSchema>;

export async function setGoalAction(
  input: SetGoalActionInput,
): Promise<ActionResult<SetGoalAnswer> & { fieldErrors?: WebApiFieldError[] }> {
  const parsed = setGoalActionSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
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

const findingKeys = { reader: z.string().min(1), idempotencyKey: id };
const findingSchema = recordFinding.input.extend(findingKeys);
const findingReportSchema = reportFindingUpload.input.extend(findingKeys);

function runFindingAction<T>(
  reader: string,
  surfaces: Surface[],
  fn: () => Promise<T>,
) {
  return answerAction(
    async () => {
      const viewer = await requireViewer(await requestAddress());
      if (viewer.userId !== reader)
        throw problem(
          409,
          "viewer.changed",
          "web.goals.checkThis.viewerChanged",
        );
      const released = await readReleasedSurfaces();
      const needed: Surface[] = ["goal_page", "goal_check_forms", ...surfaces];
      if (!needed.every((surface) => isReleased(surface, released)))
        throw problem(403, "access.denied", "web.goals.checkThis.saveFailed");
      return fn();
    },
    { messageKey: "web.goals.checkThis.saveFailed" },
  );
}

export async function recordFindingAction(
  input: z.input<typeof findingSchema>,
) {
  const checked = findingSchema.safeParse(input);
  if (!checked.success) return { ok: false as const, code: "rejected" };
  const { reader, idempotencyKey, ...body } = checked.data;
  return runFindingAction(
    reader,
    body.file ? ["web_uploads", "uploads"] : [],
    () => call(recordFinding, body, { idempotencyKey }),
  );
}

export async function reportFindingUploadAction(
  input: z.input<typeof findingReportSchema>,
) {
  const checked = findingReportSchema.safeParse(input);
  if (!checked.success) return { ok: false as const, code: "rejected" };
  const { reader, idempotencyKey, ...body } = checked.data;
  return runFindingAction(reader, ["web_uploads", "uploads"], () =>
    call(reportFindingUpload, body, {
      idempotencyKey,
      timeoutMs: getConfig().api.uploadReportTimeoutMs,
    }),
  );
}

const strictId = z.uuid();
const checkChangeActionInput = goalCheckChangeInput.extend({
  check: strictId.optional(),
  decider: strictId.optional(),
});
const changeGoalActionSchema = changeGoalInput.extend({
  namespace: strictId,
  space: strictId,
  goal: strictId,
  checks: z.array(checkChangeActionInput).optional(),
  remove: z.array(strictId).optional(),
  idempotencyKey: id,
});
const previewDropGoalSchema = z.strictObject({
  namespace: strictId,
  space: strictId,
  goal: strictId,
  revision: rev.optional(),
});
const dropGoalActionSchema = z.strictObject({
  namespace: strictId,
  space: strictId,
  goal: strictId,
  reason: z.string().trim().min(1),
  revision: rev.optional(),
  idempotencyKey: id,
});
const reopenGoalActionSchema = z.strictObject({
  namespace: strictId,
  space: strictId,
  goal: strictId,
  idempotencyKey: id,
});
const doneConditionSchema = z.strictObject({
  namespace: strictId,
  space: strictId,
  goal: strictId,
});

export type ChangeGoalActionInput = z.input<typeof changeGoalActionSchema>;
export type PreviewDropGoalActionInput = z.input<typeof previewDropGoalSchema>;
export type DropGoalActionInput = z.input<typeof dropGoalActionSchema>;
export type ReopenGoalActionInput = z.input<typeof reopenGoalActionSchema>;
export type GoalDoneConditionActionInput = z.input<typeof doneConditionSchema>;

export async function changeGoalAction(
  input: ChangeGoalActionInput,
): Promise<
  ActionResult<GoalWriteAnswer> & { fieldErrors?: WebApiFieldError[] }
> {
  const parsed = changeGoalActionSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = parsed.data;
  return runGoalAction(() => call(changeGoal, body, { idempotencyKey }));
}

export async function previewDropGoalAction(
  input: PreviewDropGoalActionInput,
): Promise<ActionResult<{ lines: string[]; effects: DropPreviewEffects }>> {
  const parsed = previewDropGoalSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  return runGoalAction(async () => {
    try {
      await call(
        dropGoal,
        { ...parsed.data, confirm: false },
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
        const preview = z.array(z.string()).safeParse(error.preview);
        const effects = dropPreviewEffects.safeParse(error.members?.effects);
        if (!preview.success || !effects.success)
          throw new WebApiError(
            422,
            "server.invalid_answer",
            "invalid_answer",
            error.detail,
          );
        return { lines: preview.data, effects: effects.data };
      }
      throw error;
    }
  });
}

export async function dropGoalAction(
  input: DropGoalActionInput,
): Promise<
  ActionResult<GoalWriteAnswer> & { fieldErrors?: WebApiFieldError[] }
> {
  const parsed = dropGoalActionSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = parsed.data;
  return runGoalAction(() =>
    call(dropGoal, { ...body, confirm: true }, { idempotencyKey }),
  );
}

export async function reopenGoalAction(
  input: ReopenGoalActionInput,
): Promise<ActionResult<GoalWriteAnswer>> {
  const parsed = reopenGoalActionSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = parsed.data;
  return runGoalAction(() => call(reopenGoal, body, { idempotencyKey }));
}

export async function getGoalDoneConditionAction(
  input: GoalDoneConditionActionInput,
): Promise<
  ActionResult<Pick<GoalDoneCondition, "id" | "key" | "terms_version" | "text">>
> {
  const parsed = doneConditionSchema.safeParse(input);
  if (!parsed.success) return { ok: false, code: "rejected" };
  return runGoalAction(async () => {
    if (!isReleased("copy_done_condition", await readReleasedSurfaces()))
      throw problem(
        403,
        "access.denied",
        "web.goalPages.page.decisionUnavailable",
      );
    const answer = await call(getGoalDoneCondition, parsed.data);
    return {
      id: answer.id,
      key: answer.key,
      terms_version: answer.terms_version,
      text: answer.text,
    };
  });
}
