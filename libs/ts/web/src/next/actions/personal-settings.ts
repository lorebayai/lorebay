"use server";

import { z } from "zod";

import { changeProfile, deleteSession } from "../../api/accounts";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

export type ProfileActionResult =
  | ActionResult<z.output<typeof changeProfile.answer>>
  | {
      ok: false;
      code: string;
      detail?: string;
      suggestion?: string;
    };

export type DeleteSessionActionResult = ActionResult<
  z.output<typeof deleteSession.answer>
>;

const updateProfileInput = z
  .object({
    viewerId: z.string().min(1),
    idempotencyKey: z.uuidv7(),
    returnPath: z.enum([routePath("settings"), routePath("settings_profile")]),
    name: z.string().optional(),
    username: z.string().optional(),
    time_zone: z.string().optional(),
  })
  .strict()
  .refine(
    ({ name, username, time_zone }) =>
      name !== undefined || username !== undefined || time_zone !== undefined,
    { error: "No profile changes were provided." },
  );

const deleteSessionInput = z
  .object({
    viewerId: z.string().min(1),
    idempotencyKey: z.uuidv7(),
    returnPath: z.literal(routePath("settings_security")),
    target: z.union([z.literal("others"), z.uuid()]),
  })
  .strict();

export async function updateProfileAction(
  raw: z.input<typeof changeProfile.input> & {
    viewerId: string;
    idempotencyKey: string;
    returnPath: string;
  },
): Promise<ProfileActionResult> {
  const parsed = updateProfileInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      detail: "Check your changes and try again.",
    };
  }
  const { viewerId, idempotencyKey, returnPath, name, username, time_zone } =
    parsed.data;
  const route =
    returnPath === routePath("settings") ? "settings" : "settings_profile";

  let suggestion: string | undefined;
  const result = await answerAction(async () => {
    const viewer = await requireViewer(returnPath);
    if (viewer.userId !== viewerId) {
      throw new WebApiError(
        409,
        "viewer.changed",
        "problem",
        "Your signed-in account changed. Reload the page to continue.",
      );
    }
    const [access, discovery] = await Promise.all([
      gate(route),
      readDiscovery(),
    ]);
    if (access.kind !== "open") {
      throw new WebApiError(
        501,
        "server.feature_unsupported",
        "problem",
        "Profile changes aren’t available on this web host.",
      );
    }
    if (
      username !== undefined &&
      !discovery.capabilities.account.includes("username_change")
    ) {
      throw new WebApiError(
        409,
        "profile.username_fixed",
        "problem",
        "Usernames can't be changed on this server.",
      );
    }
    const patch: z.input<typeof changeProfile.input> = {};
    if (name !== undefined) patch.name = name;
    if (username !== undefined) patch.username = username;
    if (time_zone !== undefined) patch.time_zone = time_zone;
    try {
      return await call(changeProfile, patch, { idempotencyKey });
    } catch (error) {
      if (error instanceof WebApiError) {
        suggestion = error.suggestion;
      }
      throw error;
    }
  }, "We couldn’t save your profile. Try again.");

  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    suggestion,
  };
}

export async function deleteSessionAction(raw: {
  viewerId: string;
  idempotencyKey: string;
  returnPath: string;
  target: string;
}): Promise<DeleteSessionActionResult> {
  const parsed = deleteSessionInput.safeParse(raw);
  if (!parsed.success) {
    return {
      ok: false,
      code: "validation.failed",
      detail: "That sign-in can’t be ended.",
    };
  }
  const { viewerId, idempotencyKey, returnPath, target } = parsed.data;
  const result = await answerAction(async () => {
    const viewer = await requireViewer(returnPath);
    if (viewer.userId !== viewerId) {
      throw new WebApiError(
        409,
        "viewer.changed",
        "problem",
        "Your signed-in account changed. Reload the page to continue.",
      );
    }
    const [access, released] = await Promise.all([
      gate("settings_security"),
      readReleasedSurfaces(),
    ]);
    if (
      access.kind !== "open" ||
      !isReleased("sign_in_security", released) ||
      !isReleased("sign_in", released)
    ) {
      throw new WebApiError(
        501,
        "server.feature_unsupported",
        "problem",
        "Sign-in management isn’t available on this web host.",
      );
    }
    return await call(deleteSession, { session: target }, { idempotencyKey });
  }, "We couldn’t end that sign-in. Try again.");

  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
}
