"use server";

import { cookies } from "next/headers";
import { z } from "zod";

import { createExport, getExport, type ExportRecord } from "../../api/exports";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";

const startSpaceExportSchema = z.strictObject({
  namespace: liveSlug,
  space: z.uuid(),
  idempotencyKey: z.uuidv7(),
});

const readSpaceExportSchema = z.strictObject({
  namespace: liveSlug,
  exportId: z.uuid(),
});

export type SpaceExportActionResult<T> =
  | { readonly ok: true; readonly value: T }
  | {
      readonly ok: false;
      readonly code: string;
      readonly detail?: string;
    };

const unavailableMessage =
  "Lorebay couldn’t get the result of this export. Try again.";

async function exportActionAnswer<T>(
  run: () => Promise<T>,
): Promise<SpaceExportActionResult<T>> {
  const address = await requestAddress();
  try {
    await requireViewer(address);
    if (!isReleased("space_settings", await readReleasedSurfaces())) {
      return {
        ok: false,
        code: "access.denied",
        detail: "This space’s settings are unavailable.",
      };
    }
    return { ok: true, value: await run() };
  } catch (error) {
    const challenge = freshChallengeCookie(error);
    if (challenge) (await cookies()).set(challenge);
    endSessionOnRefusal(error, address);
    if (error instanceof AccountStoreUnreachable) {
      return {
        ok: false,
        code: "unavailable",
        detail: "Lorebay couldn’t reach sign-in. Try again.",
      };
    }
    if (!(error instanceof WebApiError)) throw error;
    if (error.kind !== "problem" || error.status >= 500) {
      return {
        ok: false,
        code: "unavailable",
        detail: error.detail ?? unavailableMessage,
      };
    }
    return {
      ok: false,
      code: error.code,
      detail: error.detail,
    };
  }
}

export async function startSpaceExportAction(
  input: z.input<typeof startSpaceExportSchema>,
): Promise<SpaceExportActionResult<ExportRecord>> {
  const checked = startSpaceExportSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespace, space, idempotencyKey } = checked.data;
  return exportActionAnswer(() =>
    call(createExport, { namespace, space }, { idempotencyKey }),
  );
}

export async function readSpaceExportAction(
  input: z.input<typeof readSpaceExportSchema>,
): Promise<SpaceExportActionResult<ExportRecord>> {
  const checked = readSpaceExportSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespace, exportId } = checked.data;
  return exportActionAnswer(() =>
    call(getExport, { namespace, export: exportId }),
  );
}
