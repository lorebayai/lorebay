"use server";

import { z } from "zod";

import { cancelTask, taskRef, type TaskDetail } from "../../api/tasks";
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
  idempotencyKey: z.uuidv7(),
});

export async function cancelTaskAction(
  input: z.input<typeof cancelSchema>,
): Promise<ActionResult<TaskDetail>> {
  const checked = cancelSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...cancel } = checked.data;
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
    if (!isReleased("space_pages", await readReleasedSurfaces()))
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This task is unavailable.",
      );
    return call(cancelTask, cancel, { idempotencyKey });
  }, "Lorebay couldn't get the result of this change. Try again.");
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
}
