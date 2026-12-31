"use server";

import { scalarLength } from "@lorebay/ui/format";
import { z } from "zod";

import {
  acceptTask,
  declineTask,
  returnTask,
  taskDeclineReasons,
  taskRef,
  taskReturnTags,
  verifiedItemKey,
  verifyTask,
  type VerdictTaskResult,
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
      return call(verifyTask, payload, {
        idempotencyKey,
        channel: "on the web",
      });
    },
    {
      detail: "Lorebay couldn’t get the result of this check. Try again.",
      messageKey: "web.tasks.taskPage.checkUnavailable",
    },
  );
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.messageKey,
    ...(result.fieldErrors !== undefined && {
      fieldErrors: result.fieldErrors,
    }),
  };
}

const MAX_VERDICT_REASON = 2_000;

function cleanSingleLineReason(reason: string): string {
  return reason.trim().replaceAll(/\s*[\r\n]\s*/gu, " ");
}

const decideBaseSchema = {
  namespace: liveSlug,
  space: liveSlug,
  task: taskRef,
  version: z.int().positive(),
  reviewRevision: z.int().nonnegative(),
  idempotencyKey: z.uuidv7(),
};

const decideSchema = z.discriminatedUnion("verdict", [
  z.strictObject({
    ...decideBaseSchema,
    verdict: z.literal("accepted"),
  }),
  z.strictObject({
    ...decideBaseSchema,
    verdict: z.literal("changes"),
    reason: z
      .string()
      .refine((value) => !value.includes("\0"))
      .transform(cleanSingleLineReason)
      .pipe(
        z
          .string()
          .min(1)
          .refine((value) => scalarLength(value) <= MAX_VERDICT_REASON),
      ),
    tag: z.enum(taskReturnTags).optional(),
  }),
  z
    .strictObject({
      ...decideBaseSchema,
      verdict: z.literal("declined"),
      declineReason: z.enum(taskDeclineReasons),
      of: z
        .string()
        .refine((value) => !value.includes("\0"))
        .transform((value) => value.trim().toUpperCase())
        .pipe(z.string().regex(/^T-[1-9][0-9]*$/u))
        .optional(),
    })
    .refine(({ declineReason, of, task }) =>
      declineReason === "duplicate"
        ? of !== undefined && of !== task.trim().toUpperCase()
        : of === undefined,
    ),
]);

export type DecideTaskActionResult = ActionResult<VerdictTaskResult> & {
  fieldErrors?: WebApiFieldError[];
};

/** Records Accept, Request changes, or Decline on the displayed result version. */
export async function decideTaskResultAction(
  input: z.input<typeof decideSchema>,
): Promise<DecideTaskActionResult> {
  const checked = decideSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const data = checked.data;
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
      if (data.verdict === "accepted") {
        return call(
          acceptTask,
          {
            namespace: data.namespace,
            space: data.space,
            task: data.task,
            version: data.version,
            review_revision: data.reviewRevision,
          },
          { idempotencyKey: data.idempotencyKey, channel: "on the web" },
        );
      }
      if (data.verdict === "changes") {
        return call(
          returnTask,
          {
            namespace: data.namespace,
            space: data.space,
            task: data.task,
            version: data.version,
            reason: data.reason,
            ...(data.tag !== undefined && { tag: data.tag }),
            review_revision: data.reviewRevision,
          },
          { idempotencyKey: data.idempotencyKey, channel: "on the web" },
        );
      }
      return call(
        declineTask,
        {
          namespace: data.namespace,
          space: data.space,
          task: data.task,
          version: data.version,
          reason: data.declineReason,
          ...(data.of !== undefined && { of: data.of }),
          review_revision: data.reviewRevision,
        },
        { idempotencyKey: data.idempotencyKey, channel: "on the web" },
      );
    },
    {
      detail: "Lorebay couldn’t get the result of this verdict. Try again.",
      messageKey: "web.tasks.taskPage.verdictUnavailable",
    },
  );
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.messageKey,
    ...(result.fieldErrors !== undefined && {
      fieldErrors: result.fieldErrors,
    }),
  };
}
