"use server";

import { host } from "@host";
import { redirect, RedirectType } from "next/navigation";
import { getTranslations } from "next-intl/server";
import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import {
  archiveSpace,
  changeSpace,
  deleteSpace,
  restoreSpace,
  rotateJoinCode,
  spaceAccessPatch,
  type ChangedSpace,
  type JoinPromptAnswer,
} from "../../api/space-settings";
import type { ShownPreview } from "../../api/space-members";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import type { WebMessageKey } from "../../../messages";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { announceDeleted } from "../../server/deleted-notice";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import { answerAction } from "./answer-action";
import { isPreviewChangedError, previewConfirmation } from "./confirm-preview";

const changeSpaceSchema = z
  .strictObject({
    namespace: liveSlug,
    space: liveSlug,
    name: z.string().optional(),
    about: z.string().nullable().optional(),
    slug: z.string().optional(),
    agent_ok: z.boolean().optional(),
    agent_role: z.enum(["contributor", "viewer"]).optional(),
    expected_name: z.string().optional(),
    ...spaceAccessPatch,
    idempotencyKey: z.uuidv7(),
  })
  .refine(
    ({ name, about, slug, agent_ok, agent_role, ...access }) =>
      name !== undefined ||
      about !== undefined ||
      slug !== undefined ||
      agent_ok !== undefined ||
      agent_role !== undefined ||
      access.visibility !== undefined ||
      access.joining_role !== undefined ||
      access.adders !== undefined,
  );

const rotateJoinCodeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  idempotencyKey: z.uuidv7(),
});

const archiveSpaceSchema = z.strictObject({
  namespace: liveSlug,
  space: z.uuid(),
  confirm: z.boolean(),
  confirmation: z.string().optional(),
  idempotencyKey: z.uuidv7(),
});

const restoreSpaceSchema = z.strictObject({
  namespace: liveSlug,
  space: z.uuid(),
  idempotencyKey: z.uuidv7(),
});

const archivePreview = z.tuple([
  z.object({
    agents_disconnected: z.int().nonnegative(),
    tasks_canceled: z.int().nonnegative(),
    planned_tasks_returned: z.int().nonnegative(),
    requests_withdrawn: z.int().nonnegative(),
    goals_frozen: z.int().nonnegative(),
  }),
]);

export type SpaceArchivePreview = z.infer<typeof archivePreview>[0];

const deleteSpaceSchema = deleteSpace.input
  .strict()
  .extend({
    namespace: liveSlug,
    space: z.uuid(),
    idempotencyKey: z.uuidv7(),
  })
  .refine(({ confirm, name }) => !confirm || name !== undefined);

const deletePreview = z.tuple([
  z.object({
    goals: z.int().nonnegative(),
    tasks: z.int().nonnegative(),
    knowledge_entries: z.int().nonnegative(),
    files: z.int().nonnegative(),
  }),
]);

export type SpaceDeletionPreview = z.infer<typeof deletePreview>[0];

export type SpaceSettingsActionResult<T> =
  | { readonly ok: true; readonly value: T }
  | {
      readonly ok: false;
      readonly code: string;
      readonly detail?: string;
      readonly messageKey?: WebMessageKey;
      readonly field?: string;
    };

const unavailableMessage = {
  detail: "Lorebay couldn’t get the result of this change. Try again.",
  messageKey:
    "web.spaceManage.settingsAction.unavailable" as const satisfies WebMessageKey,
};

async function spaceSettingsAnswer<T>(
  run: () => Promise<T>,
): Promise<SpaceSettingsActionResult<T>> {
  const result = await answerAction(run, unavailableMessage);
  if (result.ok) return result;
  const fieldError = result.fieldErrors?.[0];
  return {
    ok: false,
    code: result.code,
    detail: fieldError?.detail ?? result.detail,
    messageKey: result.messageKey,
    field: fieldError?.field,
  };
}

async function ensureSettingsReleased(): Promise<void> {
  await requireViewer(await requestAddress());
  if (!isReleased("space_settings", await readReleasedSurfaces())) {
    const t = await getTranslations();
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      t("web.spaceManage.settingsAction.settingsUnavailable"),
    );
  }
}

export async function changeSpaceAction(
  input: z.input<typeof changeSpaceSchema>,
): Promise<SpaceSettingsActionResult<ChangedSpace>> {
  const checked = changeSpaceSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...patch } = checked.data;
  return spaceSettingsAnswer(async () => {
    await ensureSettingsReleased();
    return call(changeSpace, patch, { idempotencyKey });
  });
}

export async function rotateJoinCodeAction(
  input: z.input<typeof rotateJoinCodeSchema>,
): Promise<SpaceSettingsActionResult<JoinPromptAnswer>> {
  const checked = rotateJoinCodeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...scope } = checked.data;
  return spaceSettingsAnswer(async () => {
    await ensureSettingsReleased();
    return call(rotateJoinCode, scope, { idempotencyKey });
  });
}

export async function archiveSpaceAction(
  input: z.input<typeof archiveSpaceSchema>,
): Promise<
  SpaceSettingsActionResult<
    | ({ kind: "preview"; counts: SpaceArchivePreview } & ShownPreview)
    | { kind: "archived"; space: ChangedSpace }
  >
> {
  const checked = archiveSpaceSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  return spaceSettingsAnswer(async () => {
    await ensureSettingsReleased();
    try {
      const space = await call(archiveSpace, payload, { idempotencyKey });
      return { kind: "archived", space };
    } catch (error) {
      const changed = payload.confirm && isPreviewChangedError(error);
      if (
        !changed &&
        (payload.confirm ||
          !(error instanceof WebApiError) ||
          error.kind !== "problem" ||
          error.status !== 422 ||
          error.code !== "validation.failed")
      ) {
        throw error;
      }
      const preview = archivePreview.safeParse(error.preview);
      if (!preview.success) {
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      }
      return {
        kind: "preview",
        counts: preview.data[0],
        confirmation: previewConfirmation(error),
        changed,
      };
    }
  });
}

export async function restoreSpaceAction(
  input: z.input<typeof restoreSpaceSchema>,
): Promise<SpaceSettingsActionResult<ChangedSpace>> {
  const checked = restoreSpaceSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await spaceSettingsAnswer(async () => {
    await ensureSettingsReleased();
    return call(restoreSpace, payload, { idempotencyKey });
  });
  return !result.ok && result.messageKey === unavailableMessage.messageKey
    ? { ok: false, code: result.code }
    : result;
}

export async function deleteSpaceAction(
  input: z.input<typeof deleteSpaceSchema>,
): Promise<
  SpaceSettingsActionResult<{ kind: "preview"; counts: SpaceDeletionPreview }>
> {
  const checked = deleteSpaceSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await spaceSettingsAnswer(async () => {
    await ensureSettingsReleased();
    try {
      await call(deleteSpace, payload, { idempotencyKey });
      return { kind: "deleted" as const };
    } catch (error) {
      if (
        payload.confirm ||
        !(error instanceof WebApiError) ||
        error.kind !== "problem" ||
        error.status !== 422 ||
        !error.fieldErrors?.some(({ field }) => field === "confirm")
      ) {
        throw error;
      }
      const preview = deletePreview.safeParse(error.preview);
      if (!preview.success) {
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      }
      return { kind: "preview" as const, counts: preview.data[0] };
    }
  });
  if (result.ok && result.value.kind === "deleted") {
    if (payload.name !== undefined) {
      await announceDeleted(payload.name);
    }
    const slug = await call(getNamespace, { namespace: payload.namespace })
      .then((record) => record.slug)
      .catch(() => payload.namespace);
    redirect(
      webAddress(host.bases, routePath("namespace", { namespace: slug })).href,
      RedirectType.replace,
    );
  }
  return result as SpaceSettingsActionResult<{
    kind: "preview";
    counts: SpaceDeletionPreview;
  }>;
}
