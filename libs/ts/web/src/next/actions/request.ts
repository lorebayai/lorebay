"use server";

import { z } from "zod";

import {
  requestWrites,
  targetWrites,
  writeKeyOutcome,
  type RequestWriteResult,
} from "../../api/inbox-decisions";
import { currentProposalNotMe } from "../../api/proposal-decision";
import {
  getPersonRequest,
  listWaitingFirst,
  listWaitingNext,
  notMe,
} from "../../api/requests";
import { notMeTask, taskId } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { getConfig } from "../../server/config";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";
import { proposalReversalTarget } from "./proposal-reversal";

const requestRef = z.union([z.uuidv7(), z.string().regex(/^R-[1-9][0-9]*$/u)]);
const outcomeSchema = z.object({
  namespace: writeKeyOutcome.input.shape.namespace,
  key: writeKeyOutcome.input.shape.write_key,
});

const answerSchema = z
  .strictObject({
    namespace: liveSlug,
    space: liveSlug.optional(),
    request: requestRef,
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
        Number(Boolean(undo)) ===
        1 && !(option !== undefined && held !== undefined),
  );

const approvalSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug.optional(),
  request: requestRef,
  operation: z.enum(["approve_request", "decline_request"]),
  version: z.int().positive(),
  preview: z.string().optional(),
  reason: z.string().optional(),
  held: z.uuidv7().optional(),
  idempotencyKey: z.uuidv7(),
});

const notMePreview = z
  .array(z.string().refine((line) => Boolean(line.trim())))
  .nonempty();
const notMeInput = z.strictObject({
  namespace: z.uuidv7(),
  space: z.uuidv7(),
  request: requestRef.optional(),
  task: taskId.optional(),
  decision: z.uuidv7(),
  phase: z.enum(["preview", "confirm", "hold", "undo"]),
  held: z.uuidv7().optional(),
  preview: z.array(z.unknown()).pipe(notMePreview).optional(),
  idempotencyKey: z.uuidv7(),
});
const notMeSchema = notMeInput.refine(
  ({ request, task, phase, held, preview }) =>
    Boolean(request) !== Boolean(task) &&
    (request || phase === "preview" || phase === "confirm") &&
    (phase !== "confirm" || preview !== undefined) &&
    !(phase === "hold" && held !== undefined),
);
const proposalNotMeSchema = notMeInput
  .omit({ task: true, decision: true, held: true })
  .extend({
    request: z.uuidv7(),
    proposal: z.uuidv7(),
    target: notMe,
  })
  .refine(({ phase, preview }) => phase !== "confirm" || preview !== undefined);

type NotMeAnswer =
  | { kind: "write"; value: RequestWriteResult }
  | { kind: "preview"; items: string[] }
  | { kind: "preview-changed"; items?: string[] };

export async function nextWaitingRequest(namespace: string, request: string) {
  if (
    !z.uuidv7().safeParse(namespace).success ||
    !z.uuidv7().safeParse(request).success
  )
    return;
  if (!isReleased("inbox", await readReleasedSurfaces())) return;
  const query = {
    namespace,
    view: "waiting" as const,
    limit: getConfig().lists.largeRows,
  };
  const first = await call(listWaitingFirst, query);
  let page: Pick<typeof first, "items" | "next_cursor"> | undefined = first;
  while (page) {
    const row = page.items.find(
      (item) =>
        item.id !== request &&
        !(item.hold?.kind === "pick" && item.hold.state === "held"),
    );
    if (row) {
      const title =
        row.words &&
        ("question" in row.words
          ? row.words.question
          : "action" in row.words
            ? row.words.action
            : undefined);
      return { id: row.id, title: title || row.target?.title };
    }
    page = page.next_cursor
      ? await call(listWaitingNext, { ...query, cursor: page.next_cursor })
      : undefined;
  }
}

export async function notMeRequestAction(
  input: z.input<typeof notMeSchema>,
): Promise<ActionResult<NotMeAnswer>> {
  const checked = notMeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  return runNotMe(checked.data);
}

export async function notMeProposalAction(
  input: z.input<typeof proposalNotMeSchema>,
): Promise<ActionResult<NotMeAnswer>> {
  const checked = proposalNotMeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  return runNotMe(checked.data);
}

async function runNotMe(
  input: z.output<typeof notMeSchema> | z.output<typeof proposalNotMeSchema>,
): Promise<ActionResult<NotMeAnswer>> {
  const { idempotencyKey, namespace, space, request, phase, preview } = input;
  const task = "task" in input ? input.task : undefined;
  const result = await answerAction(
    async (): Promise<NotMeAnswer> => {
      await requireRequestWriteAccess(space, Boolean(task));
      let entry: { entry: string; version: number } | undefined;
      let decision: string | undefined;
      let held: string | undefined;
      if ("proposal" in input) {
        const row = await call(getPersonRequest, {
          namespace,
          space,
          request: input.request,
        });
        const exact =
          row.id === input.request && row.space?.id === space
            ? await proposalReversalTarget({
                namespace,
                request: row.id,
                phase,
                key: idempotencyKey,
                target: input.target,
                current: [
                  "pending",
                  "approved",
                  "resolved",
                  "rejected",
                ].includes(row.status)
                  ? currentProposalNotMe(
                      row.proposals,
                      row.id,
                      input.proposal,
                      row.resolution,
                    )
                  : undefined,
              })
            : undefined;
        if (!exact) {
          const error = new WebApiError(
            409,
            "request.version_changed",
            "problem",
          );
          error.messageKey = "web.requests.actions.unavailableRequest";
          throw error;
        }
        if (exact.operation === "not_me_knowledge") {
          entry = { entry: exact.entry.id, version: exact.version };
        } else {
          decision = exact.decision;
          if (exact.state === "held") held = exact.hold.id;
        }
      } else {
        decision = input.decision;
        held = input.held;
      }
      const body = {
        namespace,
        space,
        ...(phase === "hold" && { hold: true as const }),
        ...(phase === "undo" && {
          undo: true as const,
          ...(held !== undefined && { held }),
        }),
        ...(phase === "confirm" &&
          preview && {
            confirm: true as const,
            preview,
            ...(held !== undefined && { held }),
          }),
      };
      try {
        const value: RequestWriteResult | undefined = entry
          ? await call(
              targetWrites.not_me_knowledge,
              {
                namespace,
                space,
                ...entry,
                ...(phase === "confirm" && preview
                  ? { confirm: true as const, preview }
                  : {}),
              },
              { idempotencyKey },
            )
          : task && decision
            ? await call(
                notMeTask,
                { ...body, decision, task },
                { idempotencyKey },
              )
            : request && decision
              ? await call(
                  requestWrites.not_me_request.space,
                  { ...body, decision, request },
                  { idempotencyKey },
                )
              : undefined;
        if (!value || phase === "preview")
          throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
        if (
          (phase === "hold" || phase === "undo") &&
          (value.outcome !== "done" ||
            (!("proposal" in input) &&
              (value.hold?.kind !== "not_me" ||
                value.hold.decision !== decision ||
                value.hold.state !==
                  (phase === "hold" ? "held" : "taken_back"))))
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
          const items = notMePreview.safeParse(error.preview).data;
          if (!items)
            throw new WebApiError(
              422,
              "server.invalid_answer",
              "invalid_answer",
              error.detail,
            );
          return { kind: "preview", items };
        }
        if (
          phase === "confirm" &&
          error.status === 409 &&
          error.code === "request.preview_changed"
        ) {
          return {
            kind: "preview-changed",
            items: notMePreview.safeParse(error.preview).data,
          };
        }
        throw error;
      }
    },
    task
      ? ""
      : {
          detail: "Lorebay couldn’t get the result of this change. Try again.",
          messageKey: "web.requests.actions.unavailable",
        },
  );
  return normalizeWriteResult(result);
}

// A request without a space is decided on its namespace's page in every release set.
async function requireRequestWriteAccess(
  space: string | undefined,
  task = false,
) {
  await requireViewer(await requestAddress());
  const released = await readReleasedSurfaces();
  if (
    space !== undefined &&
    !isReleased("space_pages", released) &&
    (task || !isReleased("focused_view", released))
  ) {
    const error = new WebApiError(
      403,
      "access.denied",
      "problem",
      task ? undefined : "This request is unavailable.",
    );
    if (!task) error.messageKey = "web.requests.actions.unavailableRequest";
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
    held,
  } = checked.data;
  const result = await answerAction(
    async () => {
      await requireRequestWriteAccess(space);
      const payload = undo
        ? { version, undo, ...(held !== undefined && { held }) }
        : option !== undefined
          ? { version, option, hold: true as const }
          : {
              version,
              text: text ?? "",
              ...(held !== undefined && { held }),
            };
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
    preview,
    reason,
    held,
  } = checked.data;
  const result = await answerAction(
    async () => {
      await requireRequestWriteAccess(space);
      if (operation === "approve_request") {
        return space
          ? call(
              requestWrites.approve_request.space,
              { namespace, space, request, version, preview },
              { idempotencyKey },
            )
          : call(
              requestWrites.approve_request.namespace,
              { namespace, request, version, preview },
              { idempotencyKey },
            );
      }
      return space
        ? call(
            requestWrites.decline_request.space,
            {
              namespace,
              space,
              request,
              version,
              reason,
              ...(held !== undefined && { held }),
            },
            { idempotencyKey },
          )
        : call(
            requestWrites.decline_request.namespace,
            {
              namespace,
              request,
              version,
              reason,
              ...(held !== undefined && { held }),
            },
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

export async function writeKeyOutcomeAction(
  input: z.input<typeof outcomeSchema>,
) {
  const checked = outcomeSchema.safeParse(input);
  if (!checked.success)
    return { ok: false, code: "validation.failed" } as const;
  const { namespace, key } = checked.data;
  return answerAction(
    async () => {
      await requireViewer(await requestAddress());
      const outcome = await call(writeKeyOutcome, {
        namespace,
        write_key: key,
      });
      return outcome.state;
    },
    "",
    "idempotency.in_progress",
  );
}
