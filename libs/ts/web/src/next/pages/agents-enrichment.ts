import { z } from "zod";

import {
  listAgents,
  type AgentListPage,
  type ListedAgent,
} from "../../api/agents";
import type { Endpoint } from "../../api/endpoint";
import { readTask, type TaskDetail } from "../../api/tasks";
import { call } from "../../server/caller";
import {
  emptyAgentPageFacts,
  taskTitleKey,
  type AgentPageFacts,
} from "./agents-data";

const requestWireWords = z
  .object({
    question: z.string().optional(),
    needs: z.string().optional(),
    headline: z.string().optional(),
    action: z.string().optional(),
    ask: z.string().optional(),
    proposals: z
      .array(
        z.object({
          target: z
            .object({ kind: z.string(), id: z.string(), key: z.string() })
            .optional(),
          difference: z.array(z.string()).optional(),
        }),
      )
      .optional(),
    checks: z.array(z.object({ wording: z.string() })).optional(),
  })
  .nullable()
  .optional();

const requestWireRow = z.object({
  requester_agent_id: z.string().nullable().optional(),
  asker: z.object({ kind: z.string(), id: z.string() }).optional(),
  words: requestWireWords,
});

const listWaitingWire = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/requests",
  input: z.object({
    namespace: z.string().min(1),
    view: z.literal("waiting"),
    limit: z.int().min(1).max(100).optional(),
  }),
  answer: z.object({
    items: z.array(requestWireRow),
    also_decide: z.array(requestWireRow).optional(),
  }),
  surface: "inbox",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const readSpaceRequestWire = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
  input: z.object({
    namespace: z.string().min(1),
    space: z.string().min(1),
    request: z.string().min(1),
  }),
  answer: requestWireRow,
  surface: "inbox",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const listNamespacePeople = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/people",
  input: z.object({
    namespace: z.string().min(1),
    former: z.boolean().optional(),
    limit: z.int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(
      z.object({
        id: z.string(),
        username: z.string(),
        name: z.string(),
      }),
    ),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

function trimLine(value: string | undefined): string | undefined {
  const trimmed = value?.trim();
  return trimmed ? trimmed : undefined;
}

type RequestWireRow = z.output<typeof requestWireRow>;

function requestAgentId(row: RequestWireRow): string | undefined {
  if (row.requester_agent_id) return row.requester_agent_id;
  if (row.asker?.kind === "agent") return row.asker.id;
  return undefined;
}

function requestLine(words: RequestWireRow["words"]): string | undefined {
  if (!words) return undefined;
  return (
    trimLine(words.question) ??
    trimLine(words.needs) ??
    trimLine(words.headline) ??
    trimLine(words.action) ??
    trimLine(words.ask) ??
    trimLine(words.proposals?.[0]?.difference?.[0]) ??
    trimLine(words.proposals?.[0]?.target?.key) ??
    trimLine(words.checks?.[0]?.wording)
  );
}

async function runBounded<T, R>(
  items: readonly T[],
  limit: number,
  worker: (item: T) => Promise<R>,
): Promise<R[]> {
  const results = new Array<R>(items.length);
  let nextIndex = 0;
  async function runNext() {
    while (nextIndex < items.length) {
      const index = nextIndex++;
      const item = items[index];
      if (item !== undefined) results[index] = await worker(item);
    }
  }
  await Promise.all(
    Array.from({ length: Math.min(limit, items.length) }, () => runNext()),
  );
  return results;
}

/** Reads task titles, waiting questions, and disconnect actor names for a page of agents. */
export async function readAgentPageFacts(
  namespaceSlug: string,
  items: readonly ListedAgent[],
  viewerPersonId?: string,
): Promise<AgentPageFacts> {
  if (!items.length) return emptyAgentPageFacts();

  const taskTitles: Record<string, string> = {};
  const waitingQuestions: Record<string, string> = {};
  const actorNames: Record<string, string> = {};

  const uniqueTasks = new Map<
    string,
    { cacheKey: string; spaceSlug: string; key: string }
  >();
  for (const item of items) {
    if (!item.current_task) continue;
    const cacheKey = taskTitleKey(
      item.current_task.space.id,
      item.current_task.key,
    );
    if (!uniqueTasks.has(cacheKey)) {
      uniqueTasks.set(cacheKey, {
        cacheKey,
        spaceSlug: item.current_task.space.slug,
        key: item.current_task.key,
      });
    }
  }

  const waitingAgents = items.filter(
    (item) =>
      item.disconnected === null &&
      (item.status === "waiting_on_you" || item.status === "waiting_on"),
  );
  const waitingAgentIds = new Set(waitingAgents.map(({ id }) => id));

  const missingActors = new Set<string>();
  const queueActor = (actor: string | null | undefined, item: ListedAgent) => {
    if (!actor || actor === viewerPersonId) return;
    if (item.sponsor === actor && item.sponsor_name?.trim()) {
      actorNames[actor] = item.sponsor_name.trim();
    } else if (!actorNames[actor]) {
      missingActors.add(actor);
    }
  };
  for (const item of items) {
    queueActor(item.disconnected?.actor, item);
    for (const signIn of item.sign_ins) {
      queueActor(signIn.ending?.actor, item);
    }
  }
  for (const id of Object.keys(actorNames)) {
    missingActors.delete(id);
  }

  const taskDetails = new Map<string, TaskDetail>();

  await Promise.all([
    (async () => {
      if (!uniqueTasks.size) return;
      const resolved = await runBounded(
        [...uniqueTasks.values()],
        6,
        async (entry) => {
          try {
            const detail = await call(readTask, {
              namespace: namespaceSlug,
              space: entry.spaceSlug,
              task: entry.key,
            });
            return { entry, detail };
          } catch {
            return undefined;
          }
        },
      );
      for (const hit of resolved) {
        if (!hit) continue;
        const title = trimLine(hit.detail.title);
        if (title) taskTitles[hit.entry.cacheKey] = title;
        taskDetails.set(hit.entry.cacheKey, hit.detail);
      }
    })(),
    (async () => {
      if (!waitingAgentIds.size) return;
      try {
        const waiting = await call(listWaitingWire, {
          namespace: namespaceSlug,
          view: "waiting",
          limit: 100,
        });
        for (const req of [...waiting.items, ...(waiting.also_decide ?? [])]) {
          const agentId = requestAgentId(req);
          if (!agentId) continue;
          if (!waitingAgentIds.has(agentId)) continue;
          if (waitingQuestions[agentId]) continue;
          const line = requestLine(req.words);
          if (line) waitingQuestions[agentId] = line;
        }
      } catch {
        // Leave partial questions unset when inbox waiting read is refused.
      }
    })(),
    (async () => {
      if (!missingActors.size) return;
      try {
        let cursor: string | undefined;
        let pages = 0;
        do {
          const page = await call(listNamespacePeople, {
            namespace: namespaceSlug,
            former: true,
            limit: 100,
            cursor,
          });
          for (const person of page.items) {
            if (!missingActors.has(person.id)) continue;
            const display = trimLine(person.name) ?? trimLine(person.username);
            if (display) actorNames[person.id] = display;
            missingActors.delete(person.id);
          }
          cursor =
            missingActors.size > 0
              ? (page.next_cursor ?? undefined)
              : undefined;
          pages += 1;
        } while (cursor !== undefined && pages < 10);
      } catch {
        // Fall back gracefully when directory lookup is restricted.
      }
    })(),
  ]);

  const fallbackRequests: {
    agentId: string;
    spaceSlug: string;
    requestId: string;
  }[] = [];
  for (const agent of waitingAgents) {
    if (waitingQuestions[agent.id] || !agent.current_task) continue;
    const detail = taskDetails.get(
      taskTitleKey(agent.current_task.space.id, agent.current_task.key),
    );
    if (!detail?.waiting_requests.length) continue;
    for (const req of detail.waiting_requests.slice(0, 3)) {
      fallbackRequests.push({
        agentId: agent.id,
        spaceSlug: agent.current_task.space.slug,
        requestId: req.id,
      });
    }
  }

  if (fallbackRequests.length) {
    const fetched = await runBounded(fallbackRequests, 6, async (target) => {
      try {
        const req = await call(readSpaceRequestWire, {
          namespace: namespaceSlug,
          space: target.spaceSlug,
          request: target.requestId,
        });
        return { agentId: target.agentId, req };
      } catch {
        return undefined;
      }
    });
    for (const hit of fetched) {
      if (!hit || waitingQuestions[hit.agentId]) continue;
      const agentId = requestAgentId(hit.req);
      if (agentId && agentId !== hit.agentId) continue;
      const line = requestLine(hit.req.words);
      if (line) waitingQuestions[hit.agentId] = line;
    }
  }

  return {
    taskTitles,
    waitingQuestions,
    actorNames,
  };
}

/** Counts agents disconnected in the last 30 days, reusing the unfiltered first page when complete. */
export async function countDisconnectedAgents(
  namespaceSlug: string,
  page: AgentListPage,
  narrowed: boolean,
): Promise<number> {
  if (!narrowed && page.next_cursor === null) {
    return page.items.filter((item) => item.disconnected !== null).length;
  }
  let count = 0;
  let cursor: string | undefined;
  do {
    const slice = await call(listAgents, {
      namespace: namespaceSlug,
      all: true,
      connection: ["disconnected"],
      limit: 100,
      ...(cursor ? { cursor } : {}),
    });
    count += slice.items.length;
    cursor = slice.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return count;
}
