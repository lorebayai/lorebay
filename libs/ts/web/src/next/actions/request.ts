"use server";

import { z } from "zod";

import {
  requestWrites,
  type RequestWriteResult,
} from "../../api/inbox-decisions";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const requestRef = z.union([z.uuidv7(), z.string().regex(/^R-[1-9][0-9]*$/u)]);

const answerSchema = z
  .strictObject({
    namespace: liveSlug,
    space: liveSlug.optional(),
    request: requestRef,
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
        Number(Boolean(undo)) ===
      1,
  );

const approvalSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug.optional(),
  request: requestRef,
  operation: z.enum(["approve_request", "decline_request"]),
  version: z.int().positive(),
  reason: z.string().optional(),
  idempotencyKey: z.uuidv7(),
});

async function requireRequestWriteAccess() {
  await requireViewer(await requestAddress());
  const released = await readReleasedSurfaces();
  if (
    !isReleased("space_pages", released) &&
    !isReleased("focused_view", released)
  ) {
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      "This request is unavailable.",
    );
  }
}

function normalizeWriteResult<T>(
  result: Awaited<ReturnType<typeof answerAction<T>>>,
): ActionResult<T> {
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
}

/** Answers, holds a picked option on, or undoes a held answer on a person request. */
export async function answerRequestAction(
  input: z.input<typeof answerSchema>,
): Promise<ActionResult<RequestWriteResult>> {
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
    await requireRequestWriteAccess();
    const payload = undo
      ? { version, undo }
      : option !== undefined
        ? { version, option, hold: true as const }
        : { version, text: text ?? "" };
    const answer = space
      ? await call(
          requestWrites.answer_request.space,
          { namespace, space, request, ...payload },
          { idempotencyKey },
        )
      : await call(
          requestWrites.answer_request.namespace,
          { namespace, request, ...payload },
          { idempotencyKey },
        );
    if (
      answer.outcome !== "done" &&
      answer.outcome !== "waiting" &&
      answer.outcome !== "partly_done"
    ) {
      throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
    }
    return answer;
  }, "Lorebay couldn’t get the result of this change. Try again.");
  return normalizeWriteResult(result);
}

/** Approves or declines a person request. */
export async function decideApprovalAction(
  input: z.input<typeof approvalSchema>,
): Promise<ActionResult<RequestWriteResult>> {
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
    await requireRequestWriteAccess();
    if (operation === "approve_request") {
      return space
        ? call(
            requestWrites.approve_request.space,
            { namespace, space, request, version },
            { idempotencyKey },
          )
        : call(
            requestWrites.approve_request.namespace,
            { namespace, request, version },
            { idempotencyKey },
          );
    }
    return space
      ? call(
          requestWrites.decline_request.space,
          { namespace, space, request, version, reason },
          { idempotencyKey },
        )
      : call(
          requestWrites.decline_request.namespace,
          { namespace, request, version, reason },
          { idempotencyKey },
        );
  }, "Lorebay couldn’t get the result of this change. Try again.");
  return normalizeWriteResult(result);
}
