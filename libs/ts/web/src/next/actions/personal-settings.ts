"use server";

import { refresh } from "next/cache";
import { z } from "zod";

import { changeProfile, deleteSession } from "../../api/accounts";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { signOutAction } from "./shell";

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
    idempotencyKey: z.uuid(),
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
    idempotencyKey: z.uuid(),
    returnPath: z.enum([
      routePath("settings"),
      routePath("settings_profile"),
      routePath("settings_security"),
    ]),
    target: z.union([z.literal("current"), z.literal("others"), z.uuid()]),
  })
  .strict();

function unavailableDetail(action: "profile" | "security"): string {
  return action === "profile"
    ? "We couldn’t save your profile. Try again."
    : "We couldn’t end that sign-in. Try again.";
}

function problemResult(
  error: unknown,
  returnPath: string,
  action: "profile" | "security",
): { ok: false; code: string; detail?: string; suggestion?: string } {
  endSessionOnRefusal(error, returnPath);
  if (!(error instanceof WebApiError)) {
    throw error;
  }
  if (error.kind !== "problem" || error.status >= 500) {
    return {
      ok: false,
      code: "unavailable",
      detail: error.detail || unavailableDetail(action),
    };
  }
  if (
    action === "security" &&
    (error.code === "not_found.generic" ||
      error.code === "sign_out.only_browser")
  ) {
    refresh();
  }
  return {
    ok: false,
    code: error.code,
    detail: error.fieldErrors?.[0]?.detail ?? error.detail,
    suggestion: error.suggestion,
  };
}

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
  const viewer = await requireViewer(returnPath);
  if (viewer.userId !== viewerId) {
    return {
      ok: false,
      code: "viewer.changed",
      detail: "Your signed-in account changed. Reload the page to continue.",
    };
  }
  try {
    const [access, discovery] = await Promise.all([
      gate(route),
      readDiscovery(),
    ]);
    if (access.kind !== "open") {
      return {
        ok: false,
        code: "unavailable",
        detail: "Profile changes aren’t available on this web host.",
      };
    }
    const patch: z.input<typeof changeProfile.input> = {};
    if (name !== undefined) patch.name = name;
    if (time_zone !== undefined) patch.time_zone = time_zone;
    if (
      username !== undefined &&
      discovery.capabilities.account.includes("username_change")
    ) {
      patch.username = username;
    }
    if (Object.keys(patch).length === 0) {
      return {
        ok: false,
        code: "profile.username_fixed",
        detail: "Username changes aren’t allowed on this account.",
      };
    }
    const value = await call(changeProfile, patch, { idempotencyKey });
    refresh();
    return { ok: true, value };
  } catch (error) {
    return problemResult(error, returnPath, "profile");
  }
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
  const viewer = await requireViewer(returnPath);
  if (viewer.userId !== viewerId) {
    return {
      ok: false,
      code: "viewer.changed",
      detail: "Your signed-in account changed. Reload the page to continue.",
    };
  }
  if (target === "current") {
    return await signOutAction();
  }
  try {
    const [access, released] = await Promise.all([
      gate("settings_security"),
      readReleasedSurfaces(),
    ]);
    if (
      access.kind !== "open" ||
      !isReleased("sign_in_security", released) ||
      !isReleased("sign_in", released)
    ) {
      return {
        ok: false,
        code: "unavailable",
        detail: "Sign-in management isn’t available on this web host.",
      };
    }
    const value = await call(
      deleteSession,
      { session: target },
      { idempotencyKey },
    );
    refresh();
    return { ok: true, value };
  } catch (error) {
    return problemResult(error, returnPath, "security");
  }
}
