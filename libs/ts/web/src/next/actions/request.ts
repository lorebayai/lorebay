"use server";

import { z } from "zod";

import {
  requestWrites,
  type RequestWriteResult,
} from "../../api/inbox-decisions";
import { getTaskRequest } from "../../api/tasks";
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

const notMeSchema = z.strictObject({
  namespace: z.uuidv7(),
  space: z.uuidv7(),
  request: requestRef,
  decision: z.uuidv7(),
  phase: z.enum(["preview", "confirm", "hold", "undo"]),
  preview: z.array(z.unknown()).optional(),
  idempotencyKey: z.uuidv7(),
});

/** Result of previewing, confirming, holding, or undoing Not me on a request. */
export type NotMeRequestAnswer =
  | { kind: "write"; value: RequestWriteResult }
  | { kind: "preview"; items: unknown[] }
  | { kind: "preview-changed"; items: unknown[] | undefined };

const statusSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  request: requestRef,
});

/** Reads a task request's withdrawal state and metadata by ID. */
export async function readTaskRequestStatusAction(
  input: z.input<typeof statusSchema>,
): Promise<
  ActionResult<{
    id: string;
    status: string;
    kind: string;
    cause: string | null;
    reason: string | null;
    requester_agent_name: string | null;
    asker?: { kind: string; name?: string | null };
  }>
> {
  const checked = statusSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespace, space, request } = checked.data;
  return answerAction(
    async () => {
      const value = await call(getTaskRequest, { namespace, space, request });
      return {
        id: value.id,
        status: value.status,
        kind: value.kind,
        cause: value.cause,
        reason: value.reason,
        requester_agent_name: value.requester_agent_name,
        asker: value.asker
          ? {
              kind: value.asker.kind,
              name: "name" in value.asker ? value.asker.name : null,
            }
          : undefined,
      };
    },
    {
      detail: "Lorebay couldn’t load this request. Try again.",
      messageKey: "web.requests.read.unavailable",
    },
  );
}

/** Previews, takes back, holds, or undoes Not me on a decided request. */
export async function notMeRequestAction(
  input: z.input<typeof notMeSchema>,
): Promise<ActionResult<NotMeRequestAnswer>> {
  const checked = notMeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const {
    idempotencyKey,
    namespace,
    space,
    request,
    decision,
    phase,
    preview,
  } = checked.data;
  const result = await answerAction(
    async (): Promise<NotMeRequestAnswer> => {
      await requireRequestWriteAccess(space);
      try {
        const value = await call(
          requestWrites.not_me_request.space,
          {
            namespace,
            space,
            request,
            decision,
            ...(phase === "hold"
              ? { hold: true as const }
              : phase === "undo"
                ? { undo: true as const }
                : phase === "confirm"
                  ? { confirm: true as const, preview: preview ?? [] }
                  : {}),
          },
          { idempotencyKey },
        );
        if (phase === "preview")
          throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
        if (
          (phase === "hold" || phase === "undo") &&
          (value.outcome !== "done" ||
            value.hold?.kind !== "not_me" ||
            value.hold.decision !== decision ||
            value.hold.state !== (phase === "hold" ? "held" : "taken_back"))
        )
          throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
        return { kind: "write", value };
      } catch (error) {
        if (!(error instanceof WebApiError) || error.kind !== "problem")
          throw error;
        if (
          phase === "preview" &&
          error.status === 422 &&
          error.code === "validation.failed"
        ) {
          if (!error.preview)
            throw new WebApiError(
              422,
              "server.invalid_answer",
              "invalid_answer",
              error.detail,
            );
          return { kind: "preview", items: error.preview };
        }
        if (
          phase === "confirm" &&
          error.status === 409 &&
          error.code === "request.preview_changed"
        ) {
          return { kind: "preview-changed", items: error.preview };
        }
        throw error;
      }
    },
    {
      detail: "Lorebay couldn’t get the result of this change. Try again.",
      messageKey: "web.requests.actions.unavailable",
    },
  );
  return normalizeWriteResult(result);
}

// A request without a space is decided on its namespace's page in every release set.
async function requireRequestWriteAccess(space: string | undefined) {
  await requireViewer(await requestAddress());
  const released = await readReleasedSurfaces();
  if (
    space !== undefined &&
    !isReleased("space_pages", released) &&
    !isReleased("focused_view", released)
  ) {
    const error = new WebApiError(
      403,
      "access.denied",
      "problem",
      "This request is unavailable.",
    );
    error.messageKey = "web.requests.actions.unavailableRequest";
    throw error;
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
    messageKey: result.messageKey,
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
  const result = await answerAction(
    async () => {
      await requireRequestWriteAccess(space);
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
      return answer;
    },
    {
      detail: "Lorebay couldn’t get the result of this change. Try again.",
      messageKey: "web.requests.actions.unavailable",
    },
  );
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
  const result = await answerAction(
    async () => {
      await requireRequestWriteAccess(space);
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
    },
    {
      detail: "Lorebay couldn’t get the result of this change. Try again.",
      messageKey: "web.requests.actions.unavailable",
    },
  );
  return normalizeWriteResult(result);
}
