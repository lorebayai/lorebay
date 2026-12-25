"use server";

import { z } from "zod";

import {
  approvePersonalContextProposal,
  declinePersonalContextProposal,
  deletePersonalContext,
  deletePreview,
  proposeKnowledgeFromPersonalContext,
  setPersonalContext,
  sharePreview,
} from "../../api/personal-context";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type {
  PersonalContextRemoval,
  PersonalContextResult,
  PersonalContextSharePreview,
} from "../../views/spaces/knowledge/personal-context/personal-context-model";
import type { WebMessageKey } from "../../../messages";
import { answerAction } from "./answer-action";

const unavailable = {
  detail: "Lorebay couldn’t get the result of this change. Try again.",
  messageKey: "web.knowledge.refusal.write" as const satisfies WebMessageKey,
};
const scopeFields = { namespace: liveSlug, space: liveSlug };
const revision = z.string();
const proposal = z.string();
const line = z.number().int().positive();
const shareFields = {
  revision,
  firstLine: line,
  lastLine: line,
  path: z.string(),
  summary: z.string(),
};

const saveSchema = z.strictObject({
  ...scopeFields,
  revision,
  text: z.string(),
  idempotencyKey: z.uuidv7(),
});
const previewDeleteSchema = z.strictObject({
  ...scopeFields,
  revision,
});
const deleteSchema = z.strictObject({
  ...scopeFields,
  revision,
  idempotencyKey: z.uuidv7(),
});
const decisionSchema = z.strictObject({
  ...scopeFields,
  revision,
  proposal,
  idempotencyKey: z.uuidv7(),
});
const previewShareSchema = z.strictObject({
  ...scopeFields,
  ...shareFields,
});
const shareSchema = z.strictObject({
  ...scopeFields,
  ...shareFields,
  idempotencyKey: z.uuidv7(),
});

type Fields = Partial<Record<"path" | "summary", string>>;

async function run<Schema extends z.ZodType, Output>(
  schema: Schema,
  input: z.input<Schema>,
  write: (data: z.output<Schema>) => Promise<Output>,
): Promise<PersonalContextResult<Output>> {
  const checked = schema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  let localKey: WebMessageKey | undefined;
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
    if (!isReleased("space_pages", await readReleasedSurfaces())) {
      localKey = "web.knowledge.refusal.unavailable";
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "Knowledge is unavailable.",
      );
    }
    return write(checked.data);
  }, unavailable);
  if (result.ok) return result;
  const fields: Fields = {};
  for (const error of result.fieldErrors ?? []) {
    if ((error.field === "path" || error.field === "summary") && error.detail)
      fields[error.field] = error.detail;
  }
  if (result.code === "knowledge.path_taken" && result.detail)
    fields.path = result.detail;
  const messageKey = localKey ?? result.messageKey;
  return {
    ok: false,
    code: result.code,
    ...(result.detail !== undefined ? { detail: result.detail } : {}),
    ...(messageKey !== undefined ? { messageKey } : {}),
    ...(Object.keys(fields).length > 0 ? { fields } : {}),
  };
}

export async function savePersonalContextAction(
  input: z.input<typeof saveSchema>,
): Promise<PersonalContextResult<{ removed: PersonalContextRemoval[] }>> {
  return run(saveSchema, input, async (data) => {
    const answer = await call(
      setPersonalContext,
      {
        namespace: data.namespace,
        space: data.space,
        revision: data.revision,
        text: data.text,
      },
      { idempotencyKey: data.idempotencyKey },
    );
    return { removed: "replayed" in answer ? [] : answer.removed };
  });
}

export async function previewDeletePersonalContextAction(
  input: z.input<typeof previewDeleteSchema>,
): Promise<PersonalContextResult<{ effect: string }>> {
  return run(previewDeleteSchema, input, async (data) => {
    try {
      await call(
        deletePersonalContext,
        {
          namespace: data.namespace,
          space: data.space,
          revision: data.revision,
          confirm: false,
        },
        { idempotencyKey: newIdempotencyKey() },
      );
    } catch (error) {
      const shown = deletePreview.safeParse(
        error instanceof WebApiError && error.code === "validation.failed"
          ? error.preview?.[0]
          : undefined,
      );
      if (shown.success) return { effect: shown.data.effect };
      throw error;
    }
    throw new WebApiError(502, "server.invalid_answer", "invalid_answer");
  });
}

export async function deletePersonalContextAction(
  input: z.input<typeof deleteSchema>,
): Promise<PersonalContextResult> {
  return run(deleteSchema, input, async (data) => {
    await call(
      deletePersonalContext,
      {
        namespace: data.namespace,
        space: data.space,
        revision: data.revision,
        confirm: true,
      },
      { idempotencyKey: data.idempotencyKey },
    );
    return undefined;
  });
}

export async function approvePersonalContextAction(
  input: z.input<typeof decisionSchema>,
): Promise<PersonalContextResult> {
  return run(decisionSchema, input, async (data) => {
    await call(
      approvePersonalContextProposal,
      {
        namespace: data.namespace,
        space: data.space,
        proposal: data.proposal,
        revision: data.revision,
      },
      { idempotencyKey: data.idempotencyKey },
    );
    return undefined;
  });
}

export async function declinePersonalContextAction(
  input: z.input<typeof decisionSchema>,
): Promise<PersonalContextResult> {
  return run(decisionSchema, input, async (data) => {
    await call(
      declinePersonalContextProposal,
      {
        namespace: data.namespace,
        space: data.space,
        proposal: data.proposal,
        revision: data.revision,
      },
      { idempotencyKey: data.idempotencyKey },
    );
    return undefined;
  });
}

export async function previewSharePersonalContextAction(
  input: z.input<typeof previewShareSchema>,
): Promise<PersonalContextResult<PersonalContextSharePreview>> {
  return run(previewShareSchema, input, async (data) => {
    try {
      await call(
        proposeKnowledgeFromPersonalContext,
        {
          namespace: data.namespace,
          space: data.space,
          revision: data.revision,
          first_line: data.firstLine,
          last_line: data.lastLine,
          path: data.path,
          summary: data.summary,
          confirm: false,
        },
        { idempotencyKey: newIdempotencyKey() },
      );
    } catch (error) {
      const shown = sharePreview.safeParse(
        error instanceof WebApiError && error.code === "validation.failed"
          ? error.preview?.[0]
          : undefined,
      );
      if (shown.success) return shown.data;
      throw error;
    }
    throw new WebApiError(502, "server.invalid_answer", "invalid_answer");
  });
}

export async function sharePersonalContextAction(
  input: z.input<typeof shareSchema>,
): Promise<PersonalContextResult> {
  return run(shareSchema, input, async (data) => {
    await call(
      proposeKnowledgeFromPersonalContext,
      {
        namespace: data.namespace,
        space: data.space,
        revision: data.revision,
        first_line: data.firstLine,
        last_line: data.lastLine,
        path: data.path,
        summary: data.summary,
        confirm: true,
      },
      { idempotencyKey: data.idempotencyKey },
    );
    return undefined;
  });
}
