"use server";

import { cookies } from "next/headers";
import { z } from "zod";

import type { WebMessageKey } from "../../../messages";
import {
  createExport,
  getExport,
  getExportByScope,
  type ExportRecord,
} from "../../api/exports";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import { requireViewer } from "../../server/session";
import { answerAction } from "./answer-action";

const startSpaceExportSchema = z.strictObject({
  namespace: liveSlug,
  space: z.uuid(),
  idempotencyKey: z.uuidv7(),
  expectedPersonId: z.uuid().optional(),
});

const readSpaceExportSchema = z.strictObject({
  namespace: liveSlug,
  exportId: z.uuid(),
});

const readSpaceExportByScopeSchema = z.strictObject({
  namespace: liveSlug,
  space: z.uuid(),
});

export type SpaceExportActionResult<T> =
  | { readonly ok: true; readonly value: T }
  | {
      readonly ok: false;
      readonly code: string;
      readonly detail?: string;
      readonly messageKey?: WebMessageKey;
      readonly key?: string;
      readonly personId?: string;
    };

const unavailableRefusal = {
  detail: "Lorebay couldn’t get the result of this export. Try again.",
  messageKey:
    "web.spaceManage.spaceExport.unavailable" as const satisfies WebMessageKey,
};

type ActionOutcome<T> =
  | { readonly kind: "ok"; readonly value: T }
  | {
      readonly kind: "refused";
      readonly code: string;
      readonly detail?: string;
      readonly messageKey?: WebMessageKey;
      readonly key?: string;
      readonly personId?: string;
    };

async function exportActionAnswer<T>(
  run: () => Promise<ActionOutcome<T>>,
): Promise<SpaceExportActionResult<T>> {
  const result = await answerAction(run, unavailableRefusal);
  if (!result.ok) {
    return {
      ok: false,
      code: result.code,
      detail: result.detail,
      messageKey: result.messageKey,
    };
  }
  if (result.value.kind === "ok") {
    return { ok: true, value: result.value.value };
  }
  return {
    ok: false,
    code: result.value.code,
    detail: result.value.detail,
    messageKey: result.value.messageKey,
    key: result.value.key,
    personId: result.value.personId,
  };
}

async function ensureSettingsReleased(): Promise<
  | { readonly ok: true; readonly userId: string }
  | { readonly ok: false; readonly outcome: ActionOutcome<never> }
> {
  const viewer = await requireViewer(await requestAddress());
  if (!isReleased("space_settings", await readReleasedSurfaces())) {
    return {
      ok: false,
      outcome: {
        kind: "refused",
        code: "access.denied",
        messageKey: "web.spaceManage.spaceExport.settingsUnavailable",
      },
    };
  }
  return { ok: true, userId: viewer.userId };
}

export async function startSpaceExportAction(
  input: z.input<typeof startSpaceExportSchema>,
): Promise<SpaceExportActionResult<ExportRecord>> {
  const checked = startSpaceExportSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespace, space, idempotencyKey, expectedPersonId } = checked.data;
  return exportActionAnswer<ExportRecord>(async () => {
    const gate = await ensureSettingsReleased();
    if (!gate.ok) return gate.outcome;
    if (expectedPersonId !== undefined && gate.userId !== expectedPersonId) {
      return {
        kind: "refused",
        code: "access.denied",
        messageKey: "web.spaceManage.spaceExport.differentAccount",
      };
    }
    try {
      const value = await call(
        createExport,
        { namespace, space },
        { idempotencyKey },
      );
      return { kind: "ok", value };
    } catch (error) {
      if (
        error instanceof WebApiError &&
        error.kind === "problem" &&
        error.code === "session.fresh_sign_in_required"
      ) {
        const challenge = freshChallengeCookie(error);
        if (challenge) (await cookies()).set(challenge);
        return {
          kind: "refused",
          code: error.code,
          detail: error.detail,
          messageKey: "web.spaceManage.spaceExport.freshSignInFailed",
          key: idempotencyKey,
          personId: gate.userId,
        };
      }
      throw error;
    }
  });
}

export async function readSpaceExportAction(
  input: z.input<typeof readSpaceExportSchema>,
): Promise<SpaceExportActionResult<ExportRecord>> {
  const checked = readSpaceExportSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespace, exportId } = checked.data;
  return exportActionAnswer<ExportRecord>(async () => {
    const gate = await ensureSettingsReleased();
    if (!gate.ok) return gate.outcome;
    const value = await call(getExport, { namespace, export: exportId });
    return { kind: "ok", value };
  });
}

export async function readSpaceExportByScopeAction(
  input: z.input<typeof readSpaceExportByScopeSchema>,
): Promise<SpaceExportActionResult<ExportRecord>> {
  const checked = readSpaceExportByScopeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespace, space } = checked.data;
  return exportActionAnswer<ExportRecord>(async () => {
    const gate = await ensureSettingsReleased();
    if (!gate.ok) return gate.outcome;
    const value = await call(getExportByScope, { namespace, space });
    return { kind: "ok", value };
  });
}
