"use server";

import { getTranslations } from "next-intl/server";
import { z } from "zod";

import type { Surface } from "../../api/discovery";
import { createSpace, joinSpace, spaceVisibility } from "../../api/spaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import type { WebMessageKey } from "../../../messages";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import { answerAction } from "./answer-action";

const createSchema = z.strictObject({
  namespace: liveSlug,
  name: z.string().trim().min(1),
  slug: z.string().trim().min(1),
  visibility: spaceVisibility.optional(),
  idempotencyKey: z.uuidv7(),
});

const joinSchema = joinSpace.input.extend({
  namespace: liveSlug,
  idempotencyKey: z.uuidv7(),
});

const unavailable = {
  detail: "Lorebay couldn’t get the result of this change. Try again.",
  messageKey:
    "web.spaces.spaceAction.unavailable" as const satisfies WebMessageKey,
};

async function requireReleased(...surfaces: Surface[]) {
  await requireViewer(await requestAddress());
  const released = await readReleasedSurfaces();
  if (!surfaces.some((surface) => isReleased(surface, released))) {
    const t = await getTranslations();
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      t("web.spaces.spaceAction.pageUnavailable"),
    );
  }
}

type CreateSpaceAnswer =
  | { ok: true; value: { slug: string } }
  | {
      ok: false;
      code: string;
      detail?: string;
      messageKey?: WebMessageKey;
      suggestion?: string;
      field?: "name" | "slug";
    };

export async function createSpaceAction(
  input: z.input<typeof createSchema>,
): Promise<CreateSpaceAnswer> {
  const checked = createSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...spaceInput } = checked.data;
  const result = await answerAction(async () => {
    await requireReleased("namespace_page");
    const space = await call(createSpace, spaceInput, { idempotencyKey });
    return { slug: space.slug };
  }, unavailable);
  if (result.ok) return result;
  if (result.code === "space.slug_taken")
    return {
      ok: false,
      code: result.code,
      detail: result.detail,
      messageKey: result.messageKey,
      suggestion: result.suggestion,
      field: "slug",
    };
  const fieldError = result.fieldErrors?.find(
    (entry): entry is typeof entry & { field: "name" | "slug" } =>
      entry.field === "name" || entry.field === "slug",
  );
  if (fieldError)
    return {
      ok: false,
      code: result.code,
      detail: fieldError.detail,
      field: fieldError.field,
      ...(result.suggestion !== undefined && { suggestion: result.suggestion }),
    };
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.messageKey,
    ...(result.suggestion !== undefined && { suggestion: result.suggestion }),
  };
}

export async function joinSpaceAction(input: z.input<typeof joinSchema>) {
  const checked = joinSchema.safeParse(input);
  if (!checked.success) return { ok: false as const, code: "rejected" };
  const { idempotencyKey, ...scope } = checked.data;
  return answerAction(async () => {
    await requireReleased("namespace_page", "space_pages");
    await call(joinSpace, scope, { idempotencyKey });
  }, unavailable);
}
