"use server";

import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { z } from "zod";
import {
  fileStorageLimit,
  getFileStorage,
  removeCheckFile,
  reportFileLink,
  restoreFileVersion,
  withdrawLinkReport,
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
