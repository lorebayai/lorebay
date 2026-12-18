"use server";

import { z } from "zod";

import {
  disconnectAgent,
  type DisconnectedAgentResponse,
} from "../../api/agents";
import { getNamespace } from "../../api/namespaces";
import { listSpaces } from "../../api/spaces";
import { readTask } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import {
  personalFrameMode,
  visibleModeEntries,
} from "../../server/frame-counts";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { taskTitleKey } from "../pages/agents-data";
import { answerAction } from "./answer-action";

export type DisconnectTaskDetail = {
  title: string;
  spaceId: string;
  spaceName: string;
};

export type DisconnectActionValue = DisconnectedAgentResponse & {
  taskDetails?: Readonly<Record<string, DisconnectTaskDetail>>;
};

const disconnectSchema = z.strictObject({
  namespace: liveSlug,
  agent: z.string().min(1),
  confirm: z.boolean(),
  sponsor: z.string().min(1).optional(),
  idempotencyKey: z.uuidv7(),
});

async function resolvePreviewTaskDetails(
  namespace: string,
  response: DisconnectedAgentResponse,
): Promise<DisconnectActionValue> {
  if (!response.effects) return response;
  const previewRefs = [
    ...response.effects.canceled_task_keys.slice(0, 5),
    ...response.effects.returned_task_keys.slice(0, 5),
  ];
  if (!previewRefs.length) return response;

  const uniqueRefs = new Map<string, { spaceId: string; key: string }>();
  const neededSpaces = new Set<string>();
  for (const entry of previewRefs) {
    const cacheKey = taskTitleKey(entry.space_id, entry.key);
    if (!uniqueRefs.has(cacheKey)) {
      uniqueRefs.set(cacheKey, { spaceId: entry.space_id, key: entry.key });
      neededSpaces.add(entry.space_id);
    }
  }

  const spacesById = new Map<string, { slug: string; name: string }>();
  try {
    let cursor: string | undefined;
    let pages = 0;
    do {
      const page = await call(listSpaces, { namespace, limit: 100, cursor });
      for (const space of page.items) {
        if (neededSpaces.has(space.id)) {
          spacesById.set(space.id, { slug: space.slug, name: space.name });
        }
      }
      cursor =
        spacesById.size < neededSpaces.size
          ? (page.next_cursor ?? undefined)
          : undefined;
      pages += 1;
    } while (cursor !== undefined && pages < 10);
  } catch {
    return response;
  }

  const taskDetails: Record<string, DisconnectTaskDetail> = {};
  await Promise.all(
    [...uniqueRefs.entries()].map(async ([cacheKey, ref]) => {
      const space = spacesById.get(ref.spaceId);
      if (!space) return;
      try {
        const detail = await call(readTask, {
          namespace,
          space: space.slug,
          task: ref.key,
        });
        const title = detail.title.trim();
        if (title) {
          taskDetails[cacheKey] = {
            title,
            spaceId: ref.spaceId,
            spaceName: space.name,
          };
        }
      } catch {
        // Ignore unavailable task reads during preview.
      }
    }),
  );

  return Object.keys(taskDetails).length
    ? { ...response, taskDetails }
    : response;
}

export async function disconnectAgentAction(
  input: z.input<typeof disconnectSchema>,
): Promise<ActionResult<DisconnectActionValue>> {
  const checked = disconnectSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(
    async (): Promise<DisconnectActionValue> => {
      const address = await requestAddress();
      await requireViewer(address);
      try {
        const discovery = await readDiscovery();
        const released = new Set(discovery.surfaces);
        if (!isReleased("my_agents", released)) {
          throw new WebApiError(
            403,
            "access.denied",
            "problem",
            "Agents are unavailable here.",
          );
        }
        const record = await call(getNamespace, {
          namespace: payload.namespace,
        });
        const mode = personalFrameMode(discovery, {
          ...record,
          permissions: new Set(record.permissions),
        });
        const visible = visibleModeEntries(mode);
        if (visible && !visible.includes("my_agents")) {
          throw new WebApiError(
            403,
            "access.denied",
            "problem",
            "Agents are unavailable here.",
          );
        }
      } catch (error) {
        endSessionOnRefusal(error, address);
        throw error;
      }
      const response = await call(disconnectAgent, payload, { idempotencyKey });
      return payload.confirm
        ? response
        : resolvePreviewTaskDetails(payload.namespace, response);
    },
    "Couldn’t disconnect. Try again.",
  );
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    ...(result.detail ? { detail: result.detail } : {}),
  };
}
