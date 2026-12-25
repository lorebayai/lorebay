"use server";

import { z } from "zod";

import { addSpacePin, moveSpacePin, removeSpacePin } from "../../api/pins";
import { taskId, taskRef } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const taskPinSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  taskKey: taskRef,
  taskId,
  pinned: z.boolean(),
  place: z.int().positive().optional(),
  idempotencyKey: z.uuidv7(),
  moveKey: z.uuidv7().optional(),
});

export async function taskPinAction(
  input: z.input<typeof taskPinSchema>,
): Promise<ActionResult> {
  const checked = taskPinSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const {
    namespace,
    space,
    taskKey,
    taskId: record,
    pinned,
    place,
    idempotencyKey,
    moveKey,
  } = checked.data;
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
    if (!isReleased("pins", await readReleasedSurfaces()))
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This isn’t available on this server.",
      );
    if (pinned) {
      await call(
        addSpacePin,
        {
          namespace,
          space,
          target: `/${namespace}/${space}/tasks/${taskKey}/live`,
        },
        { idempotencyKey },
      );
      if (place !== undefined) {
        try {
          await call(
            moveSpacePin,
            { namespace, space, record, place },
            { idempotencyKey: moveKey ?? newIdempotencyKey() },
          );
        } catch (error) {
          if (
            !(error instanceof WebApiError) ||
            error.code !== "pin.place_out_of_range"
          )
            throw error;
        }
      }
      return undefined;
    }
    try {
      await call(
        removeSpacePin,
        { namespace, space, record },
        { idempotencyKey },
      );
    } catch (error) {
      if (!(error instanceof WebApiError) || error.code !== "pin.not_pinned")
        throw error;
    }
    return undefined;
  }, "Couldn’t update this pin. Try again.");
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.messageKey,
  };
}
