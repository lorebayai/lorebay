"use server";

import { z } from "zod";

import { markInboxRead } from "../../api/notifications";
import {
  cancelTask,
  fileTask,
  taskId,
  taskRef,
  type TaskDetail,
} from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";
import { answerRequestAction, decideApprovalAction } from "./request";

const fileSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  task: taskRef,
  goal: z.string().min(1),
  idempotencyKey: z.uuidv7(),
});

export async function fileTaskAction(
  input: z.input<typeof fileSchema>,
): Promise<ActionResult<TaskDetail>> {
  const checked = fileSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = checked.data;
  const result = await answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("space_pages", await readReleasedSurfaces())) {
        const error = new WebApiError(
          403,
          "access.denied",
          "problem",
          "This task is unavailable.",
        );
        error.messageKey = "web.tasks.goalPicker.taskUnavailable";
        throw error;
      }
      const task = await call(fileTask, body, { idempotencyKey });
      if (task.outcome !== "done")
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      return task;
    },
    {
      detail: "Lorebay couldn’t save the goal. Try again.",
      messageKey: "web.tasks.goalPicker.saveFailed",
    },
  );
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.messageKey,
  };
}

const cancelSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  task: taskRef,
  reason: z.string().trim().min(1),
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

const cancelPreview = z.tuple([z.string().regex(/\S/u)]);

const openedSchema = z.strictObject({ namespaceId: z.uuidv7(), task: taskId });

/** The canceled task, or the server's sentence a person confirms first. */
type TaskCancelAnswer =
  { kind: "canceled"; task: TaskDetail } | { kind: "preview"; words: string };

export async function cancelTaskAction(
  input: z.input<typeof cancelSchema>,
): Promise<ActionResult<TaskCancelAnswer>> {
  const checked = cancelSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...cancel } = checked.data;
  const result = await answerAction(async (): Promise<TaskCancelAnswer> => {
    await requireViewer(await requestAddress());
    if (!isReleased("space_pages", await readReleasedSurfaces()))
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This task is unavailable.",
      );
    try {
      const task = await call(cancelTask, cancel, { idempotencyKey });
      if (task.outcome !== "done" || task.state !== "canceled")
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      return { kind: "canceled", task };
    } catch (error) {
      if (
        cancel.confirm ||
        !(error instanceof WebApiError) ||
        error.kind !== "problem" ||
        error.status !== 422 ||
        error.code !== "validation.failed" ||
        !error.fieldErrors?.some(
          ({ field, code }) => field === "confirm" && code === "required",
        )
      )
        throw error;
      const preview = cancelPreview.safeParse(error.preview);
      if (!preview.success)
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      return { kind: "preview", words: preview.data[0] };
    }
  }, "Lorebay couldn't get the result of this change. Try again.");
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.messageKey,
  };
}

const requestIdSchema = z.uuidv7();
const answerSchema = z
  .strictObject({
    namespace: liveSlug,
    space: liveSlug,
    request: requestIdSchema,
    version: z.int().positive(),
    option: z.string().min(1).optional(),
    text: z.string().trim().min(1).optional(),
    undo: z.literal(true).optional(),
    idempotencyKey: z.uuidv7(),
  })
  .refine(
    ({ option, text, undo }) =>
      Number(option !== undefined) +
        Number(text !== undefined) +
        Number(!!undo) ===
      1,
  );

export async function answerTaskRequestAction(
  input: z.input<typeof answerSchema>,
) {
  const checked = answerSchema.safeParse(input);
  if (!checked.success) return { ok: false as const, code: "rejected" };
  return answerRequestAction(checked.data);
}

const approvalSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  request: requestIdSchema,
  operation: z.enum(["approve_request", "decline_request"]),
  version: z.int().positive(),
  reason: z.string().optional(),
  idempotencyKey: z.uuidv7(),
});

export async function decideTaskApprovalAction(
  input: z.input<typeof approvalSchema>,
) {
  const checked = approvalSchema.safeParse(input);
  if (!checked.success) return { ok: false as const, code: "rejected" };
  return decideApprovalAction(checked.data);
}

/** Marks a finished task's results read for the reader who opened it; answers how many changed. */
export async function markTaskOpenedAction(
  input: z.input<typeof openedSchema>,
): Promise<ActionResult<number>> {
  const checked = openedSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespaceId: namespace, task } = checked.data;
  return answerAction(async () => {
    await requireViewer(await requestAddress());
    if (!isReleased("inbox", await readReleasedSurfaces())) return 0;
    const answer = await call(
      markInboxRead,
      { namespace, task },
      { idempotencyKey: newIdempotencyKey() },
    );
    return answer.marked;
  }, "Lorebay couldn’t mark this result read.");
}
