"use server";

import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { z } from "zod";
import {
  deleteFileVersion,
  fileStorageLimit,
  fileTrimPlanSchema,
  fileVersionDeletePreviewSchema,
  getFileStorage,
  getFileTrimStatus,
  removeCheckFile,
  reportFileLink,
  restoreFileVersion,
  trimFileVersions,
  withdrawLinkReport,
  type FileVersionDeletePreview,
} from "../../api/files";
import { getNamespace } from "../../api/namespaces";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import { readSpace } from "../../server/space";
import { slotContext } from "../../slots";
import { answerAction } from "./answer-action";
import {
  isConfirmPreviewError,
  isPreviewChangedError,
  parseConfirmPreview,
  previewConfirmation,
} from "./confirm-preview";

const restoreInput = restoreFileVersion.input.extend({
  namespace: z.uuid(),
  space: z.uuid(),
  file: z.uuid(),
  viewer: z.string().min(1),
  idempotencyKey: z.uuidv7(),
});

async function storageRefusal(
  error: WebApiError,
  namespace: z.output<typeof getNamespace.answer>,
  space: string,
) {
  if (error.status !== 402) return;
  const members = fileStorageLimit.safeParse(
    error.members?.limit ?? error.members,
  );
  const limit = members.success
    ? members.data
    : (
        await call(getFileStorage, { namespace: namespace.id, space }).catch(
          () => undefined,
        )
      )?.limits?.find(({ kind }) => kind === "storage");
  if (!limit) return;
  const end =
    host.slots.limitLineEnd &&
    (await Promise.all([
      readDiscovery(),
      readSpace(namespace.id, space),
      getLocale(),
    ])
      .then(([discovery, record, locale]) =>
        host.slots.limitLineEnd?.(
          slotContext(
            discovery,
            { ...namespace, permissions: new Set(namespace.permissions) },
            record,
            locale,
          ),
          limit,
        ),
      )
      .catch(() => undefined));
  const t = await getTranslations();
  const values = z
    .record(z.string(), z.union([z.string(), z.number()]))
    .safeParse(limit.set_by_values ?? {});
  const messageKey = limit.set_by_code as
    Parameters<typeof t>[0] | null | undefined;
  const setBy =
    messageKey && values.success && t.has(messageKey)
      ? t(messageKey, values.data)
      : limit.set_by;
  return { stop: limit.stop, setBy, end };
}

export async function restoreFileVersionAction(
  input: z.input<typeof restoreInput>,
) {
  const checked = restoreInput.safeParse(input);
  if (!checked.success)
    return { ok: false as const, code: "rejected", detail: undefined };
  const { viewer, idempotencyKey, ...target } = checked.data;
  let limit: Awaited<ReturnType<typeof storageRefusal>>;
  const result = await answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("space_pages", await readReleasedSurfaces()))
        throw new WebApiError(404, "not_found.generic", "problem");
      const namespace = await call(getNamespace, {
        namespace: target.namespace,
      });
      if (namespace.person_id !== viewer)
        throw new WebApiError(403, "access.denied", "problem");
      try {
        return await call(restoreFileVersion, target, { idempotencyKey });
      } catch (error) {
        if (error instanceof WebApiError)
          limit = await storageRefusal(error, namespace, target.space).catch(
            () => undefined,
          );
        throw error;
      }
    },
    { messageKey: "web.files.fileView.restoreUnanswered" },
  );
  return result.ok ? result : { ...result, limit };
}

const deletePreviewInput = z.object({
  namespace: z.uuid(),
  space: z.uuid(),
  file: z.uuid(),
  version: z.number().int().positive(),
  viewer: z.string().min(1),
  idempotencyKey: z.uuidv7(),
});

const deleteVersionInput = deletePreviewInput.extend({
  reason: z.string().trim().min(1),
  confirmation: z.string().min(1),
});

export type DeleteVersionPreviewResult =
  | {
      ok: true;
      preview: FileVersionDeletePreview;
      confirmation?: string;
    }
  | { ok: false; code: string; detail?: string };

export type DeleteVersionResult =
  | { ok: true; erased: boolean }
  | {
      ok: false;
      code: "request.preview_changed";
      detail?: string;
      preview: FileVersionDeletePreview;
      confirmation?: string;
    }
  | { ok: false; code: string; detail?: string };

function extractDeletePreview(error: WebApiError): {
  preview: FileVersionDeletePreview;
  confirmation?: string;
} {
  const items = Array.isArray(error.preview) ? error.preview : [];
  const raw = items.find(
    (item): item is { kind: "record"; value: unknown } =>
      typeof item === "object" &&
      item !== null &&
      "kind" in item &&
      item.kind === "record" &&
      "value" in item,
  )?.value;
  const candidate =
    raw ??
    items.find(
      (item) => typeof item === "object" && item !== null && "number" in item,
    );
  const preview = parseConfirmPreview(candidate, (value) =>
    fileVersionDeletePreviewSchema.parse(value),
  );
  return { preview, confirmation: previewConfirmation(error) };
}

async function authorizeFileAction(namespaceId: string, viewer: string) {
  await requireViewer(await requestAddress());
  if (!isReleased("space_pages", await readReleasedSurfaces()))
    throw new WebApiError(404, "not_found.generic", "problem");
  const namespace = await call(getNamespace, { namespace: namespaceId });
  if (namespace.person_id !== viewer)
    throw new WebApiError(403, "access.denied", "problem");
}

const trimTarget = z.object({
  namespace: z.uuid(),
  space: z.uuid(),
  viewer: z.string().min(1),
});
const trimPreviewInput = trimTarget.extend({ idempotencyKey: z.uuidv7() });
const trimStartInput = trimPreviewInput.extend({
  plan: z.uuid(),
  reason: z.string().trim().min(1),
});

async function authorizeTrimAction(namespaceId: string, viewer: string) {
  await requireViewer(await requestAddress());
  if (!isReleased("trim", await readReleasedSurfaces()))
    throw new WebApiError(404, "not_found.generic", "problem");
  const namespace = await call(getNamespace, { namespace: namespaceId });
  if (namespace.person_id !== viewer)
    throw new WebApiError(403, "access.denied", "problem");
}

const trimUnanswered = {
  messageKey: "web.files.fileView.deleteUnanswered",
} as const;

export async function previewFileTrimAction(
  input: z.input<typeof trimPreviewInput>,
) {
  const checked = trimPreviewInput.safeParse(input);
  if (!checked.success)
    return { ok: false as const, code: "validation.failed", detail: undefined };
  const { viewer, idempotencyKey, ...target } = checked.data;
  return answerAction(async () => {
    await authorizeTrimAction(target.namespace, viewer);
    try {
      await call(
        trimFileVersions,
        { ...target, confirm: false, reason: "" },
        { idempotencyKey },
      );
    } catch (error) {
      if (isConfirmPreviewError(error)) {
        const preview = fileTrimPlanSchema.safeParse(error.preview?.[0]);
        if (preview.success && preview.data.space_id === target.space)
          return preview.data;
      }
      throw error;
    }
    throw new WebApiError(502, "unexpected_answer", "problem");
  }, trimUnanswered);
}

export async function startFileTrimAction(
  input: z.input<typeof trimStartInput>,
) {
  const checked = trimStartInput.safeParse(input);
  if (!checked.success)
    return { ok: false as const, code: "validation.failed", detail: undefined };
  const { viewer, idempotencyKey, ...target } = checked.data;
  return answerAction(async () => {
    await authorizeTrimAction(target.namespace, viewer);
    return call(
      trimFileVersions,
      { ...target, confirm: true },
      { idempotencyKey },
    );
  }, trimUnanswered);
}

export async function readFileTrimStatusAction(
  input: z.input<typeof trimTarget>,
) {
  const checked = trimTarget.safeParse(input);
  if (!checked.success)
    return { ok: false as const, code: "validation.failed", detail: undefined };
  const { viewer, ...target } = checked.data;
  return answerAction(async () => {
    await authorizeTrimAction(target.namespace, viewer);
    const { run } = await call(getFileTrimStatus, target);
    const storage = await call(getFileStorage, target);
    return { run, storage };
  }, trimUnanswered);
}

export async function previewDeleteFileVersionAction(
  input: z.input<typeof deletePreviewInput>,
): Promise<DeleteVersionPreviewResult> {
  const checked = deletePreviewInput.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { viewer, idempotencyKey, ...target } = checked.data;
  try {
    await authorizeFileAction(target.namespace, viewer);
    await call(
      deleteFileVersion,
      {
        ...target,
        version: String(target.version),
        reason: "",
        confirm: false,
      },
      { idempotencyKey },
    );
    return { ok: false, code: "unexpected_answer" };
  } catch (error) {
    if (isConfirmPreviewError(error)) {
      return { ok: true, ...extractDeletePreview(error) };
    }
    const answered = await answerAction(
      () => {
        throw error;
      },
      { messageKey: "web.files.fileView.deleteUnanswered" },
    );
    return answered.ok
      ? { ok: false, code: "unexpected_answer" }
      : { ok: false, code: answered.code, detail: answered.detail };
  }
}

export async function deleteFileVersionAction(
  input: z.input<typeof deleteVersionInput>,
): Promise<DeleteVersionResult> {
  const checked = deleteVersionInput.safeParse(input);
  if (!checked.success) return { ok: false, code: "validation.failed" };
  const { viewer, idempotencyKey, ...target } = checked.data;
  try {
    await authorizeFileAction(target.namespace, viewer);
    const answer = await call(
      deleteFileVersion,
      {
        ...target,
        version: String(target.version),
        confirm: true,
      },
      { idempotencyKey },
    );
    return { ok: true, erased: "tombstone" in answer };
  } catch (error) {
    if (isPreviewChangedError(error)) {
      return {
        ok: false,
        code: "request.preview_changed",
        detail: error.detail,
        ...extractDeletePreview(error),
      };
    }
    const answered = await answerAction(
      () => {
        throw error;
      },
      { messageKey: "web.files.fileView.deleteUnanswered" },
    );
    return answered.ok
      ? { ok: false, code: "unexpected_answer" }
      : { ok: false, code: answered.code, detail: answered.detail };
  }
}

const removeInput = removeCheckFile.input.extend({
  namespace: z.uuid(),
  space: z.uuid(),
  file: z.uuid(),
  confirm: z.literal(true),
  viewer: z.string().min(1),
  idempotencyKey: z.uuidv7(),
});

export async function removeCheckFileAction(
  input: z.input<typeof removeInput>,
) {
  const checked = removeInput.safeParse(input);
  if (!checked.success)
    return { ok: false as const, code: "rejected", detail: undefined };
  const { viewer, idempotencyKey, ...target } = checked.data;
  return answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("space_pages", await readReleasedSurfaces()))
        throw new WebApiError(404, "not_found.generic", "problem");
      const namespace = await call(getNamespace, {
        namespace: target.namespace,
      });
      if (namespace.person_id !== viewer)
        throw new WebApiError(403, "access.denied", "problem");
      return call(removeCheckFile, target, { idempotencyKey });
    },
    { messageKey: "web.files.fileView.removeUnanswered" },
  );
}

const linkReportInput = reportFileLink.input.extend({
  namespace: z.uuid(),
  space: z.uuid(),
  file: z.uuid(),
  viewer: z.string().min(1),
  idempotencyKey: z.uuidv7(),
});

async function runLinkReport(
  action: typeof reportFileLink,
  input: z.input<typeof linkReportInput>,
) {
  const checked = linkReportInput.safeParse(input);
  if (!checked.success)
    return { ok: false as const, code: "rejected", detail: undefined };
  const { viewer, idempotencyKey, ...target } = checked.data;
  return answerAction(
    async () => {
      await requireViewer(await requestAddress());
      if (!isReleased("space_pages", await readReleasedSurfaces()))
        throw new WebApiError(404, "not_found.generic", "problem");
      const namespace = await call(getNamespace, {
        namespace: target.namespace,
      });
      if (namespace.person_id !== viewer)
        throw new WebApiError(403, "access.denied", "problem");
      return call(action, target, { idempotencyKey });
    },
    { messageKey: "web.files.fileView.restoreUnanswered" },
  );
}

export async function reportLinkAction(input: z.input<typeof linkReportInput>) {
  return runLinkReport(reportFileLink, input);
}

export async function withdrawLinkReportAction(
  input: z.input<typeof linkReportInput>,
) {
  return runLinkReport(withdrawLinkReport, input);
}
