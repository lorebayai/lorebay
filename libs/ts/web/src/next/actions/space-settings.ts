"use server";

import { z } from "zod";

import {
  changeSpace,
  getJoinPrompt,
  rotateJoinCode,
  type ChangedSpace,
  type JoinPromptAnswer,
} from "../../api/space-settings";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import { answerAction } from "./answer-action";

const changeSpaceSchema = z
  .strictObject({
    namespace: liveSlug,
    space: liveSlug,
    name: z.string().optional(),
    about: z.string().nullable().optional(),
    slug: z.string().optional(),
    agent_ok: z.boolean().optional(),
    agent_role: z.enum(["contributor", "viewer"]).optional(),
    idempotencyKey: z.uuidv7(),
  })
  .refine(
    ({ name, about, slug, agent_ok, agent_role }) =>
      name !== undefined ||
      about !== undefined ||
      slug !== undefined ||
      agent_ok !== undefined ||
      agent_role !== undefined,
  );

const rotateJoinCodeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  idempotencyKey: z.uuidv7(),
});

export type SpaceSettingsActionResult<T> =
  | { readonly ok: true; readonly value: T }
  | {
      readonly ok: false;
      readonly code: string;
      readonly detail?: string;
      readonly field?: string;
    };

const unavailableMessage =
  "Lorebay couldn’t get the result of this change. Try again.";

async function ensureSettingsReleased(): Promise<void> {
  await requireViewer(await requestAddress());
  if (!isReleased("space_settings", await readReleasedSurfaces())) {
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      "This space’s settings are unavailable.",
    );
  }
}

export async function changeSpaceAction(
  input: z.input<typeof changeSpaceSchema>,
): Promise<SpaceSettingsActionResult<ChangedSpace>> {
  const checked = changeSpaceSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...patch } = checked.data;
  const result = await answerAction(async () => {
    await ensureSettingsReleased();
    return call(changeSpace, patch, { idempotencyKey });
  }, unavailableMessage);
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    field: result.fieldErrors?.[0]?.field,
  };
}

export async function rotateJoinCodeAction(
  input: z.input<typeof rotateJoinCodeSchema>,
): Promise<SpaceSettingsActionResult<JoinPromptAnswer>> {
  const checked = rotateJoinCodeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...scope } = checked.data;
  const result = await answerAction(async (): Promise<JoinPromptAnswer> => {
    await ensureSettingsReleased();
    try {
      return await call(rotateJoinCode, scope, { idempotencyKey });
    } catch (error) {
      // rotate-join-code rotates the code first and then reads get_space_join_prompt,
      // which answers 422 validation.failed (InvalidTool) when the lead has no live tool.
      if (
        !(error instanceof WebApiError) ||
        error.status !== 422 ||
        error.code !== "validation.failed" ||
        error.fieldErrors?.length
      ) {
        throw error;
      }
      const fallback = await call(getJoinPrompt, { ...scope, tool: "other" });
      return { ...fallback, connect_step: null };
    }
  }, unavailableMessage);
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    field: result.fieldErrors?.[0]?.field,
  };
}
