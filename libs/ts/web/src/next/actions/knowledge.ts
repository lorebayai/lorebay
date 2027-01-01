"use server";

import { getLocale } from "next-intl/server";
import { z } from "zod";

import { formats } from "@lorebay/ui/format";
import {
  approveKnowledge,
  declineKnowledge,
  dismissKnowledge,
  withdrawKnowledgeProposal,
  editKnowledge,
  eraseKnowledge,
  eraseKnowledgeProposal,
  eraseKnowledgeVersion,
  getKnowledgeRequest,
  moveKnowledge,
  notMeKnowledge,
  proposeKnowledge,
  readKnowledge,
  removeKnowledge,
  restoreKnowledge,
  reviewDateKnowledge,
  upToDateKnowledge,
  writeKnowledge,
  type KnowledgeWriteResult,
} from "../../api/knowledge";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import {
  InvalidDuplicateError,
  resolveKnowledgeDecline,
} from "../../server/knowledge-decline";
import { requireViewer } from "../../server/session";
import type { WebMessageKey } from "../../../messages";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const positive = z.number().int().positive();
const scopeFields = {
  namespace: liveSlug,
  space: liveSlug,
  idempotencyKey: z.uuidv7(),
};
// Carried by the writes that send typed text.
const reader = z.string().min(1);
const entryTarget = { ...scopeFields, entry: z.string().min(1) };
const proposalTarget = {
  ...scopeFields,
  proposal: z.uuidv7(),
  hash: z.string().min(1),
};
const entryVersionTarget = { ...entryTarget, version: positive };

const writeSchema = z.strictObject({
  ...scopeFields,
  reader,
  path: z.string().min(1),
  name: z.string().optional(),
  summary: z.string(),
  content: z.string(),
});
const editSchema = z
  .strictObject({
    ...entryVersionTarget,
    reader,
    name: z.string().nullable().optional(),
    summary: z.string().optional(),
    content: z.string().optional(),
  })
  .refine(
    ({ name, summary, content }) =>
      name !== undefined || summary !== undefined || content !== undefined,
    {
      error: "Change at least one field before saving.",
    },
  );
const moveSchema = z.strictObject({
  ...entryVersionTarget,
  reader,
  to: z.string().min(1),
  contributor: z.boolean(),
  targetKey: z.string().min(1).optional(),
  targetPath: z.string().min(1).optional(),
  name: z.string().nullable().optional(),
  summary: z.string().optional(),
  content: z.string().optional(),
  editIdempotencyKey: z.uuidv7().optional(),
});
const restoreSchema = z.strictObject({ ...entryVersionTarget, from: positive });
const removeSchema = z.strictObject(entryVersionTarget);
const eraseBase = {
  namespace: z.uuidv7(),
  space: z.uuidv7(),
  reader,
  name: z.string().min(1),
  idempotencyKey: z.uuidv7(),
};
const eraseEntrySchema = z.strictObject({
  ...eraseBase,
  entry: z.uuidv7(),
});
const eraseVersionSchema = z.strictObject({
  ...eraseBase,
  entry: z.uuidv7(),
  version: positive,
});
const eraseProposalSchema = z.strictObject({
  ...eraseBase,
  proposal: z.uuidv7(),
});
const approveSchema = z
  .strictObject({
    ...proposalTarget,
    reader: reader.optional(),
    edit: approveKnowledge.input.shape.edit,
  })
  .refine((input) => !input.edit || Boolean(input.reader));
const dismissSchema = z.strictObject({ ...scopeFields, proposal: z.uuidv7() });
const withdrawSchema = dismissSchema.extend({ request: z.uuidv7() });
const notMeTarget = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("version"), version: positive }),
  z.strictObject({ kind: z.literal("mark"), mark: z.string().min(1) }),
]);
const notMeKnowledgeSchema = z
  .strictObject({
    namespace: z.uuidv7(),
    space: z.uuidv7(),
    entry: z.uuidv7(),
    reader,
    target: notMeTarget,
    phase: z.enum(["preview", "confirm"]),
    preview: z
      .array(z.string().refine((item) => item.trim().length > 0))
      .min(1)
      .optional(),
    idempotencyKey: z.uuidv7(),
  })
  .refine(
    ({ phase, preview }) => phase !== "confirm" || preview !== undefined,
    { error: "Preview is required before confirming." },
  );
const upToDateSchema = z.strictObject({
  namespace: z.uuidv7(),
  space: z.uuidv7(),
  reader,
  entries: z
    .array(z.strictObject({ entry: z.uuidv7(), version: positive }))
    .min(1)
    .max(100),
  idempotencyKey: z.uuidv7(),
});
const reviewDateSchema = z.strictObject({
  namespace: z.uuidv7(),
  space: z.uuidv7(),
  entry: z.uuidv7(),
  reader,
  on: z
    .string()
    .regex(/^\d{4}-\d{2}-\d{2}$/u)
    .nullable(),
  idempotencyKey: z.uuidv7(),
});
const declineSchema = z.strictObject({
  ...proposalTarget,
  // The request page declines without one.
  reader: reader.optional(),
  selectedId: z.string().nullable(),
  text: z.string().optional(),
});

export type KnowledgeConflict = {
  version: number;
  merged?: string;
  conflict: {
    path: string;
    name: string;
    summary: string;
    body: string;
    rule: boolean;
    /** Unset when no one is known to have written the latest version. */
    who?: string;
    date: string;
  };
};
export type KnowledgeActionAnswer =
  | {
      kind: "entry";
      id: string;
      path: string;
      version: number;
      removed: readonly string[];
    }
  | {
      kind: "proposed";
      requestKey: string | null;
      removed: readonly string[];
      entry?: { id: string; path: string };
    }
  | ({ kind: "conflict" } & KnowledgeConflict)
  | {
      kind: "removed";
      who?: string;
      date?: string;
    }
  | {
      kind: "moved-partial";
      path: string;
      version: number;
      removed: readonly string[];
      error?: string;
      errorKey?: WebMessageKey;
      conflict?: KnowledgeConflict;
    };
export type KnowledgeProposalOutcome =
  | { kind: "done"; removed?: string[] }
  | {
      kind: "waiting";
      waitingOn: string;
      requestId: string;
      detail: string;
      messageKey?: WebMessageKey;
    };

function summarizeWrite(written: KnowledgeWriteResult): KnowledgeActionAnswer {
  if ("requests" in written) {
    return {
      kind: "proposed",
      requestKey: written.requests[0]?.key ?? null,
      removed: written.requests.flatMap((request) => request.removed),
    };
  }
  return {
    kind: "entry",
    id: written.id,
    path: written.path,
    version: written.version ?? 1,
    removed: written.removed_text,
  };
}

async function runWritableAction<Schema extends z.ZodType<object>, Output>(
  schema: Schema,
  input: z.input<Schema>,
  fallback: { detail: string; messageKey: WebMessageKey },
  run: (data: Omit<z.output<Schema>, "reader">) => Promise<Output>,
): Promise<ActionResult<Output> & { requestKey?: string }> {
  const checked = schema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  let localKey: WebMessageKey | undefined;
  const result = await answerAction(async () => {
    const { reader: sentBy, ...data } = checked.data as { reader?: string };
    const viewer = await requireViewer(await requestAddress());
    if (sentBy !== undefined && sentBy !== viewer.userId) {
      localKey = "web.knowledge.refusal.viewerChanged";
      throw new WebApiError(
        409,
        "viewer.changed",
        "problem",
        "Your signed-in account changed. Reload the page to continue.",
      );
    }
    if (!isReleased("space_pages", await readReleasedSurfaces())) {
      localKey = "web.knowledge.refusal.unavailable";
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "Knowledge is unavailable.",
      );
    }
    try {
      return await run(data as Omit<z.output<Schema>, "reader">);
    } catch (error) {
      if (error instanceof InvalidDuplicateError) localKey = error.messageKey;
      throw error;
    }
  }, fallback);
  if (result.ok) return result;
  const details = (
    result as { fieldErrors?: readonly { field: string; detail: string }[] }
  ).fieldErrors
    ?.map(({ detail }) => detail)
    .filter(Boolean);
  return {
    ok: false,
    code: result.code,
    detail: details?.length ? details.join(" ") : result.detail,
    messageKey: details?.length ? undefined : (localKey ?? result.messageKey),
    ...(result.requestKey !== undefined && { requestKey: result.requestKey }),
  };
}

async function readConflict(
  namespace: string,
  space: string,
  entry: string,
  fallbackVersion: number,
  refusal?: WebApiError,
): Promise<Extract<KnowledgeActionAnswer, { kind: "conflict" | "removed" }>> {
  const [latest, timeZone, locale] = await Promise.all([
    call(readKnowledge, { namespace, space, entry }),
    readFrameTimeZone(),
    getLocale(),
  ]);
  if (latest.state === "removed")
    return {
      kind: "removed",
      who: latest.removed?.by.name,
      date: latest.removed
        ? formats(locale, timeZone).date(latest.removed.at, Date.now())
        : undefined,
    };
  const merged = refusal?.members?.merged;
  const provenance = latest.provenance;
  const writer = provenance?.written_by;
  const putBack = provenance?.put_back;
  return {
    kind: "conflict",
    version: latest.version ?? fallbackVersion,
    merged:
      typeof merged === "string" &&
      refusal?.members?.current_version === latest.version
        ? merged
        : undefined,
    conflict: {
      path: latest.path,
      name: latest.name,
      summary: latest.summary ?? "",
      body: latest.content ?? "",
      rule: latest.rule,
      who: putBack?.by.name ?? writer?.agent?.name ?? writer?.person.name,
      date: provenance
        ? formats(locale, timeZone).date(
            putBack?.at ?? provenance.at,
            Date.now(),
          )
        : "",
    },
  };
}

const isVersionConflict = (error: unknown): error is WebApiError =>
  error instanceof WebApiError && error.code === "knowledge.version_changed";

const isEntryUnavailable = (error: unknown): error is WebApiError =>
  error instanceof WebApiError &&
  (error.status === 404 || error.code === "knowledge.entry_removed");

async function readRemovedEntry(
  namespace: string,
  space: string,
  entry: string,
): Promise<Extract<KnowledgeActionAnswer, { kind: "removed" }> | undefined> {
  try {
    const result = await readConflict(namespace, space, entry, 0);
    if (result.kind === "removed") return result;
  } catch {
    return undefined;
  }
}

export async function writeEntryAction(input: z.input<typeof writeSchema>) {
  return runWritableAction(
    writeSchema,
    input,
    {
      detail: "Lorebay couldn’t get the result of this change. Try again.",
      messageKey: "web.knowledge.refusal.write",
    },
    async ({ idempotencyKey, ...body }): Promise<KnowledgeActionAnswer> => {
      const result = summarizeWrite(
        await call(writeKnowledge, body, { idempotencyKey }),
      );
      if (result.kind !== "proposed" || !result.requestKey) return result;
      // A receipt can use the entry ID even when the proposal is approved before navigation.
      const request = await call(getKnowledgeRequest, {
        namespace: body.namespace,
        space: body.space,
        request: result.requestKey,
      }).catch(() => undefined);
      const target = request?.proposals.find(
        ({ action }) => action === "create",
      )?.target;
      return target?.path
        ? { ...result, entry: { id: target.id, path: target.path } }
        : result;
    },
  );
}

export async function editEntryAction(input: z.input<typeof editSchema>) {
  return runWritableAction(
    editSchema,
    input,
    {
      detail: "Lorebay couldn’t get the result of this change. Try again.",
      messageKey: "web.knowledge.refusal.write",
    },
    async ({ idempotencyKey, ...body }): Promise<KnowledgeActionAnswer> => {
      try {
        return summarizeWrite(
          await call(editKnowledge, body, { idempotencyKey }),
        );
      } catch (error) {
        if (isEntryUnavailable(error)) {
          const removed = await readRemovedEntry(
            body.namespace,
            body.space,
            body.entry,
          );
          if (removed) return removed;
        }
        if (!isVersionConflict(error)) throw error;
        return readConflict(
          body.namespace,
          body.space,
          body.entry,
          body.version,
          error,
        );
      }
    },
  );
}

export async function moveEntryAction(input: z.input<typeof moveSchema>) {
  return runWritableAction(
    moveSchema,
    input,
    {
      detail: "Lorebay couldn’t get the result of this move. Try again.",
      messageKey: "web.knowledge.refusal.move",
    },
    async (data): Promise<KnowledgeActionAnswer> => {
      const {
        namespace,
        space,
        entry,
        version,
        to,
        contributor,
        targetKey,
        targetPath,
        name,
        summary,
        content,
        idempotencyKey,
        editIdempotencyKey,
      } = data;
      const edits = {
        ...(name !== undefined ? { name } : {}),
        ...(summary !== undefined ? { summary } : {}),
        ...(content !== undefined ? { content } : {}),
      };
      if (contributor) {
        try {
          return summarizeWrite(
            await call(
              proposeKnowledge,
              {
                namespace,
                space,
                proposals: [
                  {
                    action: "change",
                    ...(targetKey
                      ? { target_key: targetKey }
                      : { target_path: targetPath ?? entry }),
                    version,
                    path: to,
                    ...edits,
                  },
                ],
              },
              { idempotencyKey },
            ),
          );
        } catch (error) {
          if (isEntryUnavailable(error)) {
            const removed = await readRemovedEntry(namespace, space, entry);
            if (removed) return removed;
          }
          if (!isVersionConflict(error)) throw error;
          return readConflict(namespace, space, entry, version, error);
        }
      }

      let moved: KnowledgeWriteResult;
      try {
        moved = await call(
          moveKnowledge,
          { namespace, space, entry, version, to },
          { idempotencyKey },
        );
      } catch (error) {
        if (isEntryUnavailable(error)) {
          const removed = await readRemovedEntry(namespace, space, entry);
          if (removed) return removed;
        }
        if (!isVersionConflict(error)) throw error;
        return readConflict(
          namespace,
          space,
          entry,
          version,
          Object.keys(edits).length ? undefined : error,
        );
      }
      if ("requests" in moved || Object.keys(edits).length === 0)
        return summarizeWrite(moved);
      const movedVersion = positive.parse(moved.version);
      try {
        const edited = await call(
          editKnowledge,
          {
            namespace,
            space,
            entry: moved.id,
            version: movedVersion,
            ...edits,
          },
          { idempotencyKey: editIdempotencyKey ?? idempotencyKey },
        );
        if ("requests" in edited) return summarizeWrite(edited);
        return {
          kind: "entry",
          id: edited.id,
          path: edited.path,
          version: edited.version ?? movedVersion,
          removed: [...moved.removed_text, ...edited.removed_text],
        };
      } catch (error) {
        if (isEntryUnavailable(error)) {
          const removed = await readRemovedEntry(namespace, space, moved.id);
          if (removed) return removed;
        }
        if (isVersionConflict(error)) {
          const conflict = await readConflict(
            namespace,
            space,
            moved.id,
            movedVersion,
            error,
          );
          if (conflict.kind === "removed") return conflict;
          return {
            kind: "moved-partial",
            path: moved.path,
            version: movedVersion,
            removed: moved.removed_text,
            conflict,
          };
        }
        const serverDetail =
          error instanceof WebApiError && error.detail
            ? error.detail
            : undefined;
        return {
          kind: "moved-partial",
          path: moved.path,
          version: movedVersion,
          removed: moved.removed_text,
          error:
            serverDetail ??
            "Lorebay moved the entry, then couldn’t save your text edits.",
          ...(serverDetail
            ? {}
            : { errorKey: "web.knowledge.refusal.movedPartial" as const }),
        };
      }
    },
  );
}

export async function restoreEntryAction(input: z.input<typeof restoreSchema>) {
  return runWritableAction(
    restoreSchema,
    input,
    {
      detail: "Lorebay couldn’t get the result of this restore. Try again.",
      messageKey: "web.knowledge.refusal.restore",
    },
    async ({ idempotencyKey, ...body }) =>
      summarizeWrite(await call(restoreKnowledge, body, { idempotencyKey })),
  );
}

export async function removeEntryAction(input: z.input<typeof removeSchema>) {
  return runWritableAction(
    removeSchema,
    input,
    {
      detail:
        "Lorebay couldn’t get the result of removing this entry. Try again.",
      messageKey: "web.knowledge.refusal.remove",
    },
    async ({ idempotencyKey, ...body }) =>
      summarizeWrite(await call(removeKnowledge, body, { idempotencyKey })),
  );
}

export async function approveProposalAction(
  input: z.input<typeof approveSchema>,
) {
  return runWritableAction(
    approveSchema,
    input,
    {
      detail: "Lorebay couldn’t record this approval. Try again.",
      messageKey: "web.knowledge.refusal.approve",
    },
    async ({ idempotencyKey, ...body }): Promise<KnowledgeProposalOutcome> => {
      const answer = await call(approveKnowledge, body, { idempotencyKey });
      return answer.outcome === "waiting"
        ? {
            kind: "waiting",
            waitingOn: answer.waiting_on ?? "",
            requestId: answer.request_id ?? "",
            detail: answer.detail ?? "Waiting on another approval.",
            ...(answer.detail
              ? {}
              : { messageKey: "web.knowledge.refusal.waiting" as const }),
          }
        : {
            kind: "done",
            removed: answer.removed,
          };
    },
  );
}

export async function declineProposalAction(
  input: z.input<typeof declineSchema>,
) {
  return runWritableAction(
    declineSchema,
    input,
    {
      detail: "Lorebay couldn’t record this decline. Try again.",
      messageKey: "web.knowledge.refusal.decline",
    },
    async ({
      idempotencyKey,
      namespace,
      space,
      proposal,
      hash,
      selectedId,
      text,
    }): Promise<KnowledgeProposalOutcome> => {
      const decline = await resolveKnowledgeDecline({
        namespace,
        space,
        selectedId,
        text,
      });
      await call(
        declineKnowledge,
        {
          namespace,
          space,
          proposal,
          hash,
          ...decline,
        },
        { idempotencyKey },
      );
      return { kind: "done" };
    },
  );
}

export async function dismissProposalAction(
  input: z.input<typeof dismissSchema>,
) {
  return runWritableAction(
    dismissSchema,
    input,
    {
      detail: "Lorebay couldn’t dismiss this proposal. Try again.",
      messageKey: "web.knowledge.refusal.dismiss",
    },
    async ({ idempotencyKey, ...body }): Promise<KnowledgeProposalOutcome> => {
      await call(dismissKnowledge, body, { idempotencyKey });
      return { kind: "done" };
    },
  );
}

export type NotMeKnowledgeAnswer =
  | { kind: "preview"; items: string[] }
  | { kind: "preview-changed"; items: string[] | undefined }
  | { kind: "done"; id: string; path: string };

function isPreviewLines(items: unknown): items is string[] {
  return (
    Array.isArray(items) &&
    items.length > 0 &&
    items.every((item) => typeof item === "string" && item.trim().length > 0)
  );
}

/** Previews or confirms taking back a relayed Knowledge approval or mark. */
export async function notMeKnowledgeAction(
  input: z.input<typeof notMeKnowledgeSchema>,
) {
  const isMark = input.target.kind === "mark";
  return runWritableAction(
    notMeKnowledgeSchema,
    input,
    isMark
      ? {
          detail: "Lorebay couldn’t take this back. Try again.",
          messageKey: "web.knowledge.refusal.notMeMark",
        }
      : {
          detail: "Lorebay couldn’t take this approval back. Try again.",
          messageKey: "web.knowledge.refusal.notMe",
        },
    async ({
      idempotencyKey,
      namespace,
      space,
      entry,
      target,
      phase,
      preview,
    }): Promise<NotMeKnowledgeAnswer> => {
      const selector =
        target.kind === "version"
          ? { version: target.version }
          : { mark: target.mark };
      try {
        const answer = await call(
          notMeKnowledge,
          phase === "confirm"
            ? { namespace, space, entry, ...selector, confirm: true, preview }
            : { namespace, space, entry, ...selector },
          { idempotencyKey },
        );
        if (phase === "preview") {
          throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
        }
        if (
          answer.entry.id !== entry ||
          answer.entry.path.trim().length === 0
        ) {
          throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
        }
        return { kind: "done", id: answer.entry.id, path: answer.entry.path };
      } catch (error) {
        if (
          phase === "preview" &&
          error instanceof WebApiError &&
          error.kind === "problem" &&
          error.status === 422 &&
          error.code === "validation.failed"
        ) {
          if (!isPreviewLines(error.preview)) {
            throw new WebApiError(
              422,
              "server.invalid_answer",
              "invalid_answer",
              error.detail,
            );
          }
          return { kind: "preview", items: error.preview };
        }
        if (
          phase === "confirm" &&
          error instanceof WebApiError &&
          error.kind === "problem" &&
          error.status === 409 &&
          error.code === "request.preview_changed"
        ) {
          return {
            kind: "preview-changed",
            items: isPreviewLines(error.preview) ? error.preview : undefined,
          };
        }
        throw error;
      }
    },
  );
}

export type UpToDateActionAnswer = {
  outcome: "done" | "partly_done";
  marked: { id: string; path: string; version: number; cleared: string[] }[];
  refused: {
    index: number;
    entryId?: string;
    code: string;
    message: string;
  }[];
};

export async function upToDateKnowledgeAction(
  input: z.input<typeof upToDateSchema>,
) {
  return runWritableAction(
    upToDateSchema,
    input,
    {
      detail: "Lorebay couldn’t mark these entries up to date. Try again.",
      messageKey: "web.knowledge.refusal.upToDate",
    },
    async ({
      idempotencyKey,
      namespace,
      space,
      entries,
    }): Promise<UpToDateActionAnswer> => {
      const [first, ...rest] = entries;
      if (!first) {
        throw new WebApiError(422, "validation.failed", "problem");
      }
      const answer = await call(
        upToDateKnowledge,
        {
          namespace,
          space,
          entry: first.entry,
          version: first.version,
          ...(rest.length > 0 ? { entries: rest } : {}),
        },
        { idempotencyKey },
      );
      return {
        outcome: answer.outcome,
        marked: answer.entries.map((item) => ({
          id: item.id,
          path: item.path,
          version: item.version ?? 1,
          cleared: item.cleared,
        })),
        refused: answer.refused.map((item) => ({
          index: item.index,
          entryId: item.entry_id,
          code: item.code,
          message: item.message,
        })),
      };
    },
  );
}

export async function reviewDateKnowledgeAction(
  input: z.input<typeof reviewDateSchema>,
) {
  return runWritableAction(
    reviewDateSchema,
    input,
    {
      detail: "Lorebay couldn’t save the review date. Try again.",
      messageKey: "web.knowledge.refusal.reviewDate",
    },
    async ({ idempotencyKey, namespace, space, entry, on }) => {
      const answer = await call(
        reviewDateKnowledge,
        { namespace, space, entry, on },
        { idempotencyKey },
      );
      return {
        id: answer.id,
        path: answer.path,
        reviewDate: answer.review_date ?? null,
      };
    },
  );
}

export async function withdrawProposalAction(
  input: z.input<typeof withdrawSchema>,
) {
  return runWritableAction(
    withdrawSchema,
    input,
    {
      detail: "Lorebay couldn’t take this change back. Try again.",
      messageKey: "web.knowledge.refusal.withdraw",
    },
    async ({ idempotencyKey, ...body }): Promise<KnowledgeProposalOutcome> => {
      await call(withdrawKnowledgeProposal, body, { idempotencyKey });
      return { kind: "done" };
    },
  );
}

export type EraseKnowledgeAnswer = {
  outcome: "done";
  notice?: string;
};

export async function eraseEntryAction(
  input: z.input<typeof eraseEntrySchema>,
) {
  return runWritableAction(
    eraseEntrySchema,
    input,
    {
      detail: "Lorebay couldn’t erase this entry. Try again.",
      messageKey: "web.knowledge.refusal.erase",
    },
    async ({
      idempotencyKey,
      namespace,
      space,
      entry,
      name,
    }): Promise<EraseKnowledgeAnswer> =>
      call(
        eraseKnowledge,
        { namespace, space, entry, confirm: true, name },
        { idempotencyKey },
      ),
  );
}

export async function eraseVersionAction(
  input: z.input<typeof eraseVersionSchema>,
) {
  return runWritableAction(
    eraseVersionSchema,
    input,
    {
      detail: "Lorebay couldn’t erase this version. Try again.",
      messageKey: "web.knowledge.refusal.eraseVersion",
    },
    async ({
      idempotencyKey,
      namespace,
      space,
      entry,
      version,
      name,
    }): Promise<EraseKnowledgeAnswer> =>
      call(
        eraseKnowledgeVersion,
        {
          namespace,
          space,
          entry,
          version: String(version),
          confirm: true,
          name,
        },
        { idempotencyKey },
      ),
  );
}

export async function eraseProposalAction(
  input: z.input<typeof eraseProposalSchema>,
) {
  return runWritableAction(
    eraseProposalSchema,
    input,
    {
      detail: "Lorebay couldn’t erase this proposal. Try again.",
      messageKey: "web.knowledge.refusal.eraseProposal",
    },
    async ({
      idempotencyKey,
      namespace,
      space,
      proposal,
      name,
    }): Promise<EraseKnowledgeAnswer> =>
      call(
        eraseKnowledgeProposal,
        { namespace, space, proposal, confirm: true, name },
        { idempotencyKey },
      ),
  );
}
