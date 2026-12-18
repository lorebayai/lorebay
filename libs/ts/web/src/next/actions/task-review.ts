"use server";

import { z } from "zod";

import {
  taskRef,
  verifiedItemKey,
  verifyTask,
  type VerifyTaskResult,
} from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError, type WebApiFieldError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const LINK_MAX_BYTES = 2048;

function isEvidenceLink(value: string): boolean {
  if (
    /[\s\p{Cc}]/u.test(value) ||
    value !== value.trim() ||
    new TextEncoder().encode(value).byteLength > LINK_MAX_BYTES
  )
    return false;
  const parsed = URL.parse(value);
  return Boolean(
    parsed &&
    (parsed.protocol === "http:" || parsed.protocol === "https:") &&
    parsed.host &&
    !parsed.username &&
    !parsed.password,
  );
}

const verifySchema = z
  .strictObject({
    namespace: liveSlug,
    space: liveSlug,
    task: taskRef,
    version: z.int().positive(),
    item: verifiedItemKey,
    pass: z.boolean(),
    evidence: z.string().refine(isEvidenceLink).optional(),
    note: z
      .string()
      .refine((value) => !value.includes("\0"))
      .transform((value) => value.trim())
      .pipe(z.string().min(1).max(20_000))
      .optional(),
    idempotencyKey: z.uuidv7(),
  })
  .refine(
    ({ pass, evidence, note }) =>
      pass || evidence !== undefined || note !== undefined,
  );

export type VerifyTaskActionResult = ActionResult<VerifyTaskResult> & {
  fieldErrors?: WebApiFieldError[];
};

/** Records a reader's verification check outcome on one Verified item. */
export async function verifyTaskAction(
  input: z.input<typeof verifySchema>,
): Promise<VerifyTaskActionResult> {
  const checked = verifySchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
    if (!isReleased("space_pages", await readReleasedSurfaces()))
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This task is unavailable.",
      );
    return call(verifyTask, payload, {
      idempotencyKey,
      channel: "on the web",
    });
  }, "Lorebay couldn’t get the result of this check. Try again.");
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    ...(result.fieldErrors !== undefined && {
      fieldErrors: result.fieldErrors,
    }),
  };
}
