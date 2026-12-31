"use server";

import { z } from "zod";
import { getLocale } from "next-intl/server";

import {
  disconnectAgent,
  removeAgentFromSpace,
  disconnectSignIn,
  getAgentPrompt,
  listAgents,
  type AgentControlResponse,
  type DisconnectedAgentResponse,
  type ListedAgent,
} from "../../api/agents";
import type { Surface } from "../../api/discovery";
import { getNamespace } from "../../api/namespaces";
import { getGoal } from "../../api/objects";
import { isMemberSpace, listSpaces } from "../../api/spaces";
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
import type { WebMessageKey } from "../../../messages";
import type { ActionResult } from "../../shell/action-result";
import { harnessFor, taskTitleKey } from "../pages/agents-data";
import { answerAction } from "./answer-action";

export type DisconnectTaskDetail = {
  title: string;
  spaceId: string;
  spaceName: string;
  spaceSlug: string;
  shortLink?: string;
};

export type DisconnectGoalDetail = {
  title: string;
  spaceId: string;
  spaceName: string;
};

export type DisconnectActionValue = DisconnectedAgentResponse & {
  taskDetails?: Readonly<Record<string, DisconnectTaskDetail>>;
  goalDetails?: Readonly<Record<string, DisconnectGoalDetail>>;
  stopPrompt?: string;
};

export type DisconnectSignInActionValue = AgentControlResponse & {
  agentDetails?: Readonly<
    Record<string, { keepsWorking: boolean; harness?: string }>
  >;
};

async function resolvePreviewDetails<
  Preview extends Pick<DisconnectedAgentResponse, "effects">,
>(
  namespace: string,
  response: Preview,
  resolveTasks: boolean,
): Promise<
  Preview & {
    taskDetails?: Readonly<Record<string, DisconnectTaskDetail>>;
    goalDetails?: Readonly<Record<string, DisconnectGoalDetail>>;
  }
> {
  if (!response.effects) return response;
  const taskRefs = resolveTasks
    ? [
        ...response.effects.canceled_task_keys.slice(0, 5),
        ...response.effects.returned_task_keys.slice(0, 5),
      ]
    : [];
  const goalRefs = response.effects.released_goal_keys.slice(0, 5);
  if (!taskRefs.length && !goalRefs.length) return response;

  const uniqueTasks = new Map<string, { spaceId: string; key: string }>();
  const uniqueGoals = new Map<string, { spaceId: string; key: string }>();
  const neededSpaces = new Set<string>();
  for (const entry of taskRefs) {
    const cacheKey = taskTitleKey(entry.space_id, entry.key);
    if (!uniqueTasks.has(cacheKey)) {
      uniqueTasks.set(cacheKey, { spaceId: entry.space_id, key: entry.key });
      neededSpaces.add(entry.space_id);
    }
  }
  for (const entry of goalRefs) {
    const cacheKey = taskTitleKey(entry.space_id, entry.key);
    if (!uniqueGoals.has(cacheKey)) {
      uniqueGoals.set(cacheKey, { spaceId: entry.space_id, key: entry.key });
      neededSpaces.add(entry.space_id);
    }
  }

  const spacesById = new Map<string, { name: string; slug: string }>();
  try {
    let cursor: string | undefined;
    let pages = 0;
    do {
      const page = await call(listSpaces, { namespace, limit: 100, cursor });
      for (const space of page.items.filter(isMemberSpace)) {
        if (neededSpaces.has(space.id)) {
          spacesById.set(space.id, { name: space.name, slug: space.slug });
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
  const goalDetails: Record<string, DisconnectGoalDetail> = {};
  await Promise.all([
    ...[...uniqueTasks.entries()].map(async ([cacheKey, ref]) => {
      const space = spacesById.get(ref.spaceId);
      if (!space) return;
      try {
        const detail = await call(readTask, {
          namespace,
          space: ref.spaceId,
          task: ref.key,
        });
        const title = detail.title.trim();
        if (title) {
          taskDetails[cacheKey] = {
            title,
            spaceId: ref.spaceId,
            spaceName: space.name,
            spaceSlug: space.slug,
            ...(detail.short_link ? { shortLink: detail.short_link } : {}),
          };
        }
      } catch {
        // Ignore unavailable task reads during preview.
      }
    }),
    ...[...uniqueGoals.entries()].map(async ([cacheKey, ref]) => {
      const space = spacesById.get(ref.spaceId);
      if (!space) return;
      try {
        const detail = await call(getGoal, {
          namespace,
          space: ref.spaceId,
          goal: ref.key,
        });
        const title = detail.title.trim();
        if (title) {
          goalDetails[cacheKey] = {
            title,
            spaceId: ref.spaceId,
            spaceName: space.name,
          };
        }
      } catch {
        // Ignore unavailable goal reads during preview.
      }
    }),
  ]);

  return {
    ...response,
    ...(Object.keys(taskDetails).length ? { taskDetails } : {}),
    ...(Object.keys(goalDetails).length ? { goalDetails } : {}),
  };
}

const disconnectSchema = z.strictObject({
  namespace: liveSlug,
  agent: z.string().min(1),
  confirm: z.boolean(),
  sponsor: z.string().min(1).optional(),
  stopPrompt: z.boolean().optional(),
  idempotencyKey: z.uuidv7(),
});

interface AgentEntry {
  surface: Surface;
  entryId: string;
}

async function runGatedAgentAction<T>(
  namespace: string,
  entries: readonly AgentEntry[],
  unavailable: string | { detail: string; messageKey: WebMessageKey },
  action: () => Promise<T>,
): Promise<ActionResult<T>> {
  const result = await answerAction(async () => {
    const address = await requestAddress();
    await requireViewer(address);
    try {
      const discovery = await readDiscovery();
      const released = new Set(discovery.surfaces);
      const open = entries.filter(({ surface }) =>
        isReleased(surface, released),
      );
      if (!open.length) {
        const err = new WebApiError(
          403,
          "access.denied",
          "problem",
          "Agents are unavailable here.",
        );
        err.messageKey = "web.agentPages.disconnect.unavailable";
        throw err;
      }
      const record = await call(getNamespace, { namespace });
      const mode = personalFrameMode(
        discovery,
        { ...record, permissions: new Set(record.permissions) },
        await getLocale(),
      );
      const visible = visibleModeEntries(mode);
      if (visible && !open.some(({ entryId }) => visible.includes(entryId))) {
        const err = new WebApiError(
          403,
          "access.denied",
          "problem",
          "Agents are unavailable here.",
        );
        err.messageKey = "web.agentPages.disconnect.unavailable";
        throw err;
      }
    } catch (error) {
      endSessionOnRefusal(error, address);
      throw error;
    }
    return action();
  }, unavailable);
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    ...(result.detail ? { detail: result.detail } : {}),
    ...(result.messageKey ? { messageKey: result.messageKey } : {}),
  };
}

export async function disconnectAgentAction(
  input: z.input<typeof disconnectSchema>,
): Promise<ActionResult<DisconnectActionValue>> {
  const checked = disconnectSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const {
    idempotencyKey,
    stopPrompt: wantStopPrompt,
    ...payload
  } = checked.data;
  const entries =
    payload.sponsor !== undefined
      ? [{ surface: "agent_registry" as const, entryId: "agent_registry" }]
      : [
          { surface: "my_agents" as const, entryId: "my_agents" },
          { surface: "agent_view" as const, entryId: "agent" },
        ];
  return runGatedAgentAction(
    payload.namespace,
    entries,
    {
      detail: "Couldn’t disconnect. Try again.",
      messageKey: "web.agentPages.disconnect.failed",
    },
    async () => {
      const response = await call(disconnectAgent, payload, { idempotencyKey });
      if (payload.confirm) return response;
      const detailed = await resolvePreviewDetails(
        payload.namespace,
        response,
        payload.sponsor === undefined,
      );
      if (!wantStopPrompt) return detailed;
      try {
        const prompt = await call(getAgentPrompt, {
          namespace: payload.namespace,
          agent: payload.agent,
          kind: "stop",
        });
        return { ...detailed, stopPrompt: prompt.prompt };
      } catch {
        return detailed;
      }
    },
  );
}

const removeFromSpaceSchema = z.strictObject({
  // A renamed org's slug can pass to another; the ID stays this one.
  namespace: z.uuid(),
  space: z.string().min(1),
  agent: z.string().min(1),
  sponsor: z.string().min(1).optional(),
  confirm: z.boolean(),
  idempotencyKey: z.uuidv7(),
});

export async function removeAgentFromSpaceAction(
  input: z.input<typeof removeFromSpaceSchema>,
) {
  const checked = removeFromSpaceSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" } as const;
  const { idempotencyKey, ...payload } = checked.data;
  return runGatedAgentAction(
    payload.namespace,
    [{ surface: "agent_view", entryId: "agent" }],
    {
      detail: "Couldn’t remove the agent. Try again.",
      messageKey: "web.agentPages.disconnect.removeActionFailed",
    },
    async () => {
      const response = await call(removeAgentFromSpace, payload, {
        idempotencyKey,
      });
      return payload.confirm
        ? response
        : resolvePreviewDetails(payload.namespace, response, true);
    },
  );
}

const disconnectSignInSchema = z.strictObject({
  namespace: liveSlug,
  signIn: z.string().min(1),
  confirm: z.boolean(),
  idempotencyKey: z.uuidv7(),
});

async function resolveSignInAgentDetails(
  namespace: string,
  signInId: string,
  response: AgentControlResponse,
): Promise<DisconnectSignInActionValue> {
  if (!response.agents.length) return response;
  const byId = new Map<string, ListedAgent>();
  try {
    let cursor: string | undefined;
    let pages = 0;
    do {
      const page = await call(listAgents, { namespace, limit: 100, cursor });
      for (const item of page.items) byId.set(item.id, item);
      cursor = page.next_cursor ?? undefined;
      pages += 1;
    } while (cursor !== undefined && pages < 10);
  } catch {
    return response;
  }

  const agentDetails: Record<
    string,
    { keepsWorking: boolean; harness?: string }
  > = {};
  for (const agent of response.agents) {
    const listed = byId.get(agent.id);
    if (!listed) continue;
    const keepsWorking = listed.sign_ins.some(
      (s) =>
        s.id !== signInId && s.state !== "disconnected" && s.ending == null,
    );
    agentDetails[agent.id] = { keepsWorking, harness: harnessFor(listed) };
  }
  return Object.keys(agentDetails).length
    ? { ...response, agentDetails }
    : response;
}

export async function disconnectSignInAction(
  input: z.input<typeof disconnectSignInSchema>,
): Promise<ActionResult<DisconnectSignInActionValue>> {
  const checked = disconnectSignInSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, signIn, ...payload } = checked.data;
  return runGatedAgentAction(
    payload.namespace,
    [{ surface: "agent_view", entryId: "agent" }],
    {
      detail: "Couldn’t disconnect this sign-in. Try again.",
      messageKey: "web.agentPages.disconnect.signInActionFailed",
    },
    async () => {
      const response = await call(
        disconnectSignIn,
        { ...payload, sign_in: signIn },
        { idempotencyKey },
      );
      return payload.confirm
        ? response
        : resolveSignInAgentDetails(payload.namespace, signIn, response);
    },
  );
}
