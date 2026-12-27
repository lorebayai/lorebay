"use server";

import { z } from "zod";
import { offerTask, type TaskOfferAnswer } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const inputSchema = offerTask.input.extend({
  namespace: liveSlug,
  space: liveSlug,
  note: z.string().trim().optional(),
  idempotencyKey: z.uuidv7(),
});

export async function offerTaskAction(
  input: z.input<typeof inputSchema>,
): Promise<ActionResult<TaskOfferAnswer>> {
  const checked = inputSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, note, ...body } = checked.data;
  const result = await answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("space_pages", await readReleasedSurfaces())) {
        const error = new WebApiError(403, "access.denied", "problem");
        error.messageKey = "web.taskOffer.dialog.unavailable";
        throw error;
      }
      const answer = await call(
        offerTask,
        { ...body, ...(note && { note }) },
        { idempotencyKey },
      );
      if (answer.outcome !== "done")
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      return answer;
    },
    {
      detail: "Lorebay couldn’t send the offer. Try again.",
      messageKey: "web.taskOffer.dialog.sendFailed",
    },
  );
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.fieldErrors?.[0] ? undefined : result.messageKey,
  };
}
