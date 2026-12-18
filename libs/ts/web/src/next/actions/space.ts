"use server";

import { z } from "zod";

import { createSpace } from "../../api/spaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import { answerAction } from "./answer-action";

const createSchema = z.strictObject({
  namespace: liveSlug,
  name: z.string().trim().min(1),
  slug: z.string().trim().min(1),
  idempotencyKey: z.uuidv7(),
});

type CreateSpaceAnswer =
  | { ok: true; value: { slug: string } }
  | {
      ok: false;
      code: string;
      detail?: string;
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
    await requireViewer(await requestAddress());
    if (!isReleased("namespace_page", await readReleasedSurfaces()))
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This page is unavailable.",
      );
    const space = await call(createSpace, spaceInput, { idempotencyKey });
    return { slug: space.slug };
  }, "Lorebay couldn’t get the result of this change. Try again.");
  if (result.ok) return result;
  if (result.code === "space.slug_taken")
    return {
      ok: false,
      code: result.code,
      detail: result.detail,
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
    };
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
}
