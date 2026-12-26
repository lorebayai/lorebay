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
import type { Surface } from "../../api/discovery";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import { signInUnreachableKey } from "../../shell/action-result";

const exportScopeKindSchema = z.enum(["space", "personal", "org"]);
export type ExportScopeKind = z.infer<typeof exportScopeKindSchema>;

const hasMatchingSpace = ({
  kind,
  space,
}: {
  kind: ExportScopeKind;
  space?: string;
}) => (kind === "space") === (space !== undefined);

const startExportSchema = z
  .strictObject({
    kind: exportScopeKindSchema,
    namespace: z.uuid(),
    space: z.uuid().optional(),
    idempotencyKey: z.uuidv7(),
    expectedPersonId: z.uuid().optional(),
  })
  .refine(hasMatchingSpace);

const readExportSchema = z
  .strictObject({
    kind: exportScopeKindSchema,
    namespace: z.uuid(),
    space: z.uuid().optional(),
    exportId: z.uuid(),
  })
  .refine(hasMatchingSpace);

const readExportByScopeSchema = z
  .strictObject({
    kind: exportScopeKindSchema,
    namespace: z.uuid(),
    space: z.uuid().optional(),
  })
  .refine(hasMatchingSpace);

export type ExportActionResult<T> =
  | { readonly ok: true; readonly value: T }
  | {
      readonly ok: false;
      readonly code: string;
      readonly detail?: string;
      readonly messageKey?: WebMessageKey;
      readonly unanswered?: true;
      readonly key?: string;
      readonly personId?: string;
    };

const unavailableRefusal = {
  detail: "Lorebay couldn’t get the result of this export. Try again.",
  messageKey:
    "web.dataExport.export.unavailable" as const satisfies WebMessageKey,
};

const scopeSurface: Record<ExportScopeKind, Surface> = {
  space: "space_settings",
  org: "namespace_settings",
  personal: "profile",
};

type ActionOutcome<T> =
  | { readonly kind: "ok"; readonly value: T }
  | {
      readonly kind: "refused";
      readonly code: string;
      readonly detail?: string;
      readonly messageKey?: WebMessageKey;
      readonly unanswered?: true;
      readonly key?: string;
      readonly personId?: string;
    };

async function exportActionAnswer<T>(
  run: () => Promise<ActionOutcome<T>>,
): Promise<ExportActionResult<T>> {
  try {
    const outcome = await run();
    if (outcome.kind === "ok") return { ok: true, value: outcome.value };
    return {
      ok: false,
      code: outcome.code,
      detail: outcome.detail,
      messageKey: outcome.messageKey,
      unanswered: outcome.unanswered,
      key: outcome.key,
      personId: outcome.personId,
    };
  } catch (error) {
    endSessionOnRefusal(error, await requestAddress());
    if (error instanceof AccountStoreUnreachable) {
      return {
        ok: false,
        code: "unavailable",
        unanswered: true,
        detail: "Lorebay couldn't reach sign-in. Try again.",
        messageKey: signInUnreachableKey,
      };
    }
    if (!(error instanceof WebApiError)) throw error;
    // A transport drop, 5xx or 408 leaves whether the API started the job unknown.
    if (
      error.kind !== "problem" ||
      error.status >= 500 ||
      error.status === 408
    ) {
      return {
        ok: false,
        code:
          error.kind === "problem" && error.status === 408
            ? error.code
            : "unavailable",
        unanswered: true,
        ...(error.detail !== undefined
          ? { detail: error.detail }
          : unavailableRefusal),
      };
    }
    return {
      ok: false,
      code: error.code,
      detail: error.detail,
      ...(error.messageKey !== undefined && { messageKey: error.messageKey }),
    };
  }
}

async function ensureScopeReleased(
  kind: ExportScopeKind,
): Promise<
  | { readonly ok: true; readonly userId: string }
  | { readonly ok: false; readonly outcome: ActionOutcome<never> }
> {
  const viewer = await requireViewer(await requestAddress());
  if (!isReleased(scopeSurface[kind], await readReleasedSurfaces())) {
    return {
      ok: false,
      outcome: {
        kind: "refused",
        code: "access.denied",
        messageKey: "web.dataExport.export.settingsUnavailable",
      },
    };
  }
  return { ok: true, userId: viewer.userId };
}

export async function startExportAction(
  input: z.input<typeof startExportSchema>,
): Promise<ExportActionResult<ExportRecord>> {
  const checked = startExportSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { kind, namespace, space, idempotencyKey, expectedPersonId } =
    checked.data;
  return exportActionAnswer<ExportRecord>(async () => {
    const gate = await ensureScopeReleased(kind);
    if (!gate.ok) return gate.outcome;
    if (expectedPersonId !== undefined && gate.userId !== expectedPersonId) {
      return {
        kind: "refused",
        code: "access.denied",
        messageKey: "web.dataExport.export.differentAccount",
      };
    }
    try {
      const value = await call(
        createExport,
        space !== undefined ? { namespace, space } : { namespace, org: true },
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
          messageKey: "web.dataExport.export.freshSignInFailed",
          key: idempotencyKey,
          personId: gate.userId,
        };
      }
      throw error;
    }
  });
}

export async function readExportAction(
  input: z.input<typeof readExportSchema>,
): Promise<ExportActionResult<ExportRecord>> {
  const checked = readExportSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { kind, namespace, exportId } = checked.data;
  return exportActionAnswer<ExportRecord>(async () => {
    const gate = await ensureScopeReleased(kind);
    if (!gate.ok) return gate.outcome;
    const value = await call(getExport, { namespace, export: exportId });
    return { kind: "ok", value };
  });
}

export async function readExportByScopeAction(
  input: z.input<typeof readExportByScopeSchema>,
): Promise<ExportActionResult<ExportRecord>> {
  const checked = readExportByScopeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { kind, namespace, space } = checked.data;
  return exportActionAnswer<ExportRecord>(async () => {
    const gate = await ensureScopeReleased(kind);
    if (!gate.ok) return gate.outcome;
    const value = await call(
      getExportByScope,
      space !== undefined ? { namespace, space } : { namespace, org: true },
    );
    return { kind: "ok", value };
  });
}
