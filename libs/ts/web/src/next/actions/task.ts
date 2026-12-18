"use server";

import { z } from "zod";

import {
  answerTaskRequest,
  approveTaskRequest,
  cancelTask,
  declineTaskRequest,
  taskRef,
  type TaskDetail,
} from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const cancelSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  task: taskRef,
  reason: z.string().trim().min(1),
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

const cancelPreview = z.tuple([z.string().regex(/\S/u)]);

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
): Promise<ActionResult<z.output<typeof answerTaskRequest.answer>>> {
  const checked = answerSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const {
    idempotencyKey,
    namespace,
    space,
    request,
    version,
    option,
    text,
    undo,
  } = checked.data;
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
    if (!isReleased("space_pages", await readReleasedSurfaces()))
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This task is unavailable.",
      );
    const body = undo
      ? { namespace, space, request, version, undo }
      : option !== undefined
        ? { namespace, space, request, version, option, hold: true as const }
        : { namespace, space, request, version, text: text ?? "" };
    return call(answerTaskRequest, body, {
      idempotencyKey,
      channel: "on the web",
    });
  }, "Lorebay couldn’t get the result of this change. Try again.");
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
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
): Promise<ActionResult<z.output<typeof approveTaskRequest.answer>>> {
  const checked = approvalSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const {
    idempotencyKey,
    namespace,
    space,
    request,
    operation,
    version,
    reason,
  } = checked.data;
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
    if (!isReleased("space_pages", await readReleasedSurfaces()))
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This task is unavailable.",
      );
    return operation === "approve_request"
      ? call(
          approveTaskRequest,
          { namespace, space, request, version },
          { idempotencyKey, channel: "on the web" },
        )
      : call(
          declineTaskRequest,
          { namespace, space, request, version, reason },
          { idempotencyKey, channel: "on the web" },
        );
  }, "Lorebay couldn’t get the result of this change. Try again.");
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
}
