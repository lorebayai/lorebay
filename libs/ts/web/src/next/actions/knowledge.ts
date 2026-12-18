"use server";

import { z } from "zod";

import {
  editKnowledge,
  readKnowledge,
  writeKnowledge,
  type KnowledgeWriteResult,
} from "../../api/knowledge";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { noticeDate } from "../../tables/notice-change";
import { answerAction } from "./answer-action";

const writeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  path: z.string().min(1),
  name: z.string().optional(),
  summary: z.string(),
  content: z.string(),
  idempotencyKey: z.uuidv7(),
});

const editSchema = z
  .strictObject({
    namespace: liveSlug,
    space: liveSlug,
    entry: z.string().min(1),
    version: z.number().int().positive(),
    name: z.string().nullable().optional(),
    summary: z.string().optional(),
    content: z.string().optional(),
    idempotencyKey: z.uuidv7(),
  })
  .refine(
    ({ name, summary, content }) =>
      name !== undefined || summary !== undefined || content !== undefined,
    { error: "Change at least one field before saving." },
  );

export type KnowledgeConflict = {
  version: number;
  conflict: { body: string; who: string; date: string };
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
    }
  | ({ kind: "conflict" } & KnowledgeConflict);

function formatProblem(
  result: Extract<ActionResult<KnowledgeActionAnswer>, { ok: false }> & {
    fieldErrors?: readonly { field: string; detail: string }[];
  },
): ActionResult<KnowledgeActionAnswer> {
  const details = result.fieldErrors
    ?.map(({ detail }) => detail)
    .filter(Boolean);
  return {
    ok: false,
    code: result.code,
    detail: details && details.length > 0 ? details.join(" ") : result.detail,
  };
}

function summarizeWrite(written: KnowledgeWriteResult): KnowledgeActionAnswer {
  if ("requests" in written) {
    const first = written.requests[0];
    return {
      kind: "proposed",
      requestKey: first?.key ?? null,
      removed: written.requests.flatMap((request) => request.removed),
    };
  }
  return {
    kind: "entry",
    id: written.id,
    path: written.path,
    version: written.version ?? 1,
    removed: written.removed,
  };
}

async function ensureWritableSession() {
  await requireViewer(await requestAddress());
  if (!isReleased("space_pages", await readReleasedSurfaces())) {
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      "Knowledge is unavailable.",
    );
  }
}

export async function writeEntryAction(
  input: z.input<typeof writeSchema>,
): Promise<ActionResult<KnowledgeActionAnswer>> {
  const checked = writeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = checked.data;
  const result = await answerAction(async () => {
    await ensureWritableSession();
    return summarizeWrite(await call(writeKnowledge, body, { idempotencyKey }));
  }, "Lorebay couldn’t get the result of this change. Try again.");
  return result.ok ? result : formatProblem(result);
}

export async function editEntryAction(
  input: z.input<typeof editSchema>,
): Promise<ActionResult<KnowledgeActionAnswer>> {
  const checked = editSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = checked.data;
  const result = await answerAction(
    async (): Promise<KnowledgeActionAnswer> => {
      await ensureWritableSession();
      try {
        return summarizeWrite(
          await call(editKnowledge, body, { idempotencyKey }),
        );
      } catch (error) {
        if (
          !(error instanceof WebApiError) ||
          error.code !== "knowledge.version_changed"
        ) {
          throw error;
        }
        const [latest, timeZone] = await Promise.all([
          call(readKnowledge, {
            namespace: body.namespace,
            space: body.space,
            entry: body.entry,
          }),
          readFrameTimeZone(),
        ]);
        return {
          kind: "conflict",
          version: latest.version ?? body.version,
          conflict: {
            body: latest.content ?? "",
            who: latest.applied_by ?? "A teammate",
            date: latest.applied_at
              ? noticeDate(latest.applied_at, timeZone)
              : "",
          },
        };
      }
    },
    "Lorebay couldn’t get the result of this change. Try again.",
  );
  return result.ok ? result : formatProblem(result);
}
