"use server";

import { z } from "zod";

import type { WebMessageKey } from "../../../messages";
import {
  isRetryableUploadStatus,
  startTaskUpload,
  reportUpload,
  type UploadFileAnswer,
  type UploadStoreAnswer,
} from "../../api/files";
import { markInboxRead } from "../../api/notifications";
import {
  askTaskSponsor,
  cancelTask,
  fileTask,
  readTask,
  sponsorQuestionTask,
  taskId,
  taskRef,
  type TaskDetail,
} from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readReleasedSurfaces } from "../../server/discovery";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import {
  signInUnreachableKey,
  type ActionResult,
} from "../../shell/action-result";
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
  idempotencyKey: z.uuidv7(),
});

const openedSchema = z.strictObject({ namespaceId: z.uuidv7(), task: taskId });

const sponsorScope = askTaskSponsor.input.pick({
  namespace: true,
  space: true,
  task: true,
});
const sponsorSchema = askTaskSponsor.input.extend({
  idempotencyKey: z.uuidv7(),
});

export async function readSponsorQuestionTask(
  input: z.input<typeof sponsorScope>,
) {
  const parsed = sponsorScope.safeParse(input);
  if (!parsed.success) return { ok: false as const, code: "rejected" };
  return answerAction(
    async () => {
      await requireViewer(await requestAddress());
      return sponsorQuestionTask.parse(await call(readTask, parsed.data));
    },
    { messageKey: "web.tasks.taskPage.sponsorQuestionUnavailable" },
  );
}

export async function askTaskSponsorAction(
  input: z.input<typeof sponsorSchema>,
): Promise<ActionResult<string | null>> {
  const checked = sponsorSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...question } = checked.data;
  const result = await answerAction(
    async () => {
      await requireViewer(await requestAddress());
      const answer = await call(askTaskSponsor, question, { idempotencyKey });
      return answer.waits_on?.name ?? null;
    },
    { messageKey: "web.tasks.taskPage.sponsorQuestionFailed" },
    "idempotency.in_progress",
  );
  if (result.ok) return result;
  return {
    ...result,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
}

export async function cancelTaskAction(
  input: z.input<typeof cancelSchema>,
): Promise<ActionResult<TaskDetail>> {
  const checked = cancelSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...cancel } = checked.data;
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
        error.messageKey = "web.tasks.taskPage.unavailable";
        throw error;
      }
      const task = await call(
        cancelTask,
        { ...cancel, confirm: true },
        { idempotencyKey },
      );
      if (task.outcome !== "done" || task.state !== "canceled")
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      return task;
    },
    {
      detail: "Lorebay couldn't get the result of this change. Try again.",
      messageKey: "web.tasks.taskPage.changeUnavailable",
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
    held: z.uuidv7().optional(),
    idempotencyKey: z.uuidv7(),
  })
  .refine(
    ({ option, text, undo, held }) =>
      Number(option !== undefined) +
        Number(text !== undefined) +
        Number(!!undo) ===
        1 && !(option !== undefined && held !== undefined),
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
  held: z.uuidv7().optional(),
  idempotencyKey: z.uuidv7(),
});

export async function decideTaskApprovalAction(
  input: z.input<typeof approvalSchema>,
) {
  const checked = approvalSchema.safeParse(input);
  if (!checked.success) return { ok: false as const, code: "rejected" };
  return decideApprovalAction(checked.data);
}

export type TaskUploadActionResult<T> =
  | { ok: true; value: T }
  | {
      ok: false;
      kind: "refused" | "failed";
      status: number;
      code: string;
      detail?: string;
      messageKey?: WebMessageKey;
      retryAfter?: string;
    };

function isRetryableUploadError(error: WebApiError): boolean {
  if (error.status === 501) return false;
  if (error.kind !== "problem") return true;
  return isRetryableUploadStatus(error.status, error.code);
}

function invalidUploadAnswer(): never {
  throw new WebApiError(502, "server.invalid_answer", "invalid_answer");
}

async function checkUploadAccess(expectedAccountId: string): Promise<void> {
  const viewer = await requireViewer(await requestAddress());
  if (viewer.userId !== expectedAccountId) {
    const error = new WebApiError(409, "viewer.changed", "problem");
    error.messageKey = "web.tasks.taskPage.viewerChanged";
    throw error;
  }
  const released = await readReleasedSurfaces();
  if (
    !isReleased("web", released) ||
    !isReleased("web_uploads", released) ||
    !isReleased("uploads", released) ||
    !isReleased("space_pages", released)
  ) {
    const error = new WebApiError(501, "server.feature_unsupported", "problem");
    error.messageKey = "web.tasks.taskPage.uploadUnavailable";
    throw error;
  }
}

async function runTaskUploadAction<T>(
  run: () => Promise<T>,
): Promise<TaskUploadActionResult<T>> {
  try {
    return { ok: true, value: await run() };
  } catch (error) {
    endSessionOnRefusal(error, await requestAddress());
    if (error instanceof AccountStoreUnreachable) {
      return {
        ok: false,
        kind: "failed",
        status: 503,
        code: "unavailable",
        messageKey: signInUnreachableKey,
      };
    }
    if (!(error instanceof WebApiError)) throw error;
    return {
      ok: false,
      kind: isRetryableUploadError(error) ? "failed" : "refused",
      status: error.status,
      code: error.code,
      detail: error.fieldErrors?.[0]?.detail ?? error.detail,
      ...(error.messageKey !== undefined && { messageKey: error.messageKey }),
      ...(error.retryAfter !== undefined && { retryAfter: error.retryAfter }),
    };
  }
}

const uploadStartSchema = z.strictObject({
  accountId: z.string().min(1),
  namespace: z.uuidv7(),
  space: z.uuidv7(),
  task: taskId,
  name: z.string().min(1),
  size: z.number().int().nonnegative(),
  idempotencyKey: z.uuidv7(),
});

export async function startTaskUploadAction(
  input: z.input<typeof uploadStartSchema>,
): Promise<TaskUploadActionResult<UploadStoreAnswer | UploadFileAnswer>> {
  const checked = uploadStartSchema.safeParse(input);
  if (!checked.success)
    return { ok: false, kind: "refused", status: 400, code: "rejected" };
  const { accountId, idempotencyKey, size, ...target } = checked.data;
  return runTaskUploadAction(async () => {
    await checkUploadAccess(accountId);
    const answer = await call(
      startTaskUpload,
      {
        ...target,
        ...(size === 0
          ? { content: "", encoding: "utf-8" as const }
          : { size }),
      },
      { idempotencyKey },
    );
    if (
      answer.namespace_id !== target.namespace ||
      answer.space_id !== target.space ||
      answer.task_id !== target.task
    ) {
      invalidUploadAnswer();
    }
    return answer;
  });
}

const uploadReportSchema = z.strictObject({
  accountId: z.string().min(1),
  namespace: z.uuidv7(),
  space: z.uuidv7(),
  file: z.uuidv7(),
  store: z.uuidv7(),
  sent: z.number().int().nonnegative(),
  idempotencyKey: z.uuidv7(),
});

export async function reportTaskUploadAction(
  input: z.input<typeof uploadReportSchema>,
): Promise<TaskUploadActionResult<UploadFileAnswer>> {
  const checked = uploadReportSchema.safeParse(input);
  if (!checked.success)
    return { ok: false, kind: "refused", status: 400, code: "rejected" };
  const { accountId, idempotencyKey, ...target } = checked.data;
  return runTaskUploadAction(async () => {
    await checkUploadAccess(accountId);
    const answer = await call(reportUpload, target, {
      idempotencyKey,
      timeoutMs: getConfig().api.uploadReportTimeoutMs,
    });
    if (
      answer.namespace_id !== target.namespace ||
      answer.space_id !== target.space ||
      answer.id !== target.file ||
      answer.store_id !== target.store
    ) {
      invalidUploadAnswer();
    }
    return answer;
  });
}

/** Marks a finished task's results read for the reader who opened it; answers how many changed. */
export async function markTaskOpenedAction(
  input: z.input<typeof openedSchema>,
): Promise<ActionResult<number>> {
  const checked = openedSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespaceId: namespace, task } = checked.data;
  return answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("inbox", await readReleasedSurfaces())) return 0;
      const answer = await call(
        markInboxRead,
        { namespace, task },
        { idempotencyKey: newIdempotencyKey() },
      );
      return answer.marked;
    },
    {
      detail: "Lorebay couldn’t mark this result read.",
      messageKey: "web.tasks.taskPage.markReadUnavailable",
    },
  );
}
