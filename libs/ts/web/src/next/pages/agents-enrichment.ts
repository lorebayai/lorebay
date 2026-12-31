import { z } from "zod";

import {
  listAgents,
  type AgentListPage,
  type ListedAgent,
} from "../../api/agents";
import { goalText } from "../../api/decision-review";
import type { Endpoint } from "../../api/endpoint";
import {
  getNamespacePersonRequest,
  getPersonRequest,
  type PersonRequestDetail,
} from "../../api/requests";
import { readTask, readTaskById, type TaskDetail } from "../../api/tasks";
import { call } from "../../server/caller";
import {
  emptyAgentPageFacts,
  registryApiInput,
  taskTitleKey,
  type AgentPageFacts,
  type RegistryQuery,
} from "./agents-data";
import { isSupportedFocusedRequest } from "./request-projection";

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
    checks: z.array(z.object({ wording: goalText })).optional(),
  })
  .nullable()
  .optional();

const requestWireRow = z.object({
  id: z.string().min(1),
  space: z
    .object({ slug: z.string().min(1) })
    .nullable()
    .optional(),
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

async function readRequestDetail(
  namespace: string,
  request: string,
  spaceSlug?: string | null,
): Promise<PersonRequestDetail> {
  return spaceSlug
    ? call(getPersonRequest, { namespace, space: spaceSlug, request })
    : call(getNamespacePersonRequest, { namespace, request });
}

function requestLine(
  words: RequestWireRow["words"] | PersonRequestDetail["words"],
): string | undefined {
  if (!words) return undefined;
  const candidates: (string | undefined)[] = [];
  if ("question" in words) candidates.push(words.question);
  if ("needs" in words) candidates.push(words.needs);
  if ("headline" in words) candidates.push(words.headline);
  if ("action" in words) candidates.push(words.action);
  if ("ask" in words) candidates.push(words.ask);
  if ("proposals" in words) {
    const first = words.proposals?.[0];
    if (first && "target" in first) {
      candidates.push(first.difference?.[0]);
      candidates.push(first.target?.key);
    }
  }
  if ("checks" in words)
    candidates.push(
      words.checks?.[0]?.wording.parts
        .map((part) => ("quoted" in part ? part.quoted : part.inferred))
        .join(" "),
    );
  for (const value of candidates) {
    const line = trimLine(value);
    if (line) return line;
  }
  return undefined;
}

export async function runBounded<T, R>(
  items: readonly T[],
  worker: (item: T) => Promise<R>,
): Promise<R[]> {
  const parallelReads = 6;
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
    Array.from({ length: Math.min(parallelReads, items.length) }, () =>
      runNext(),
    ),
  );
  return results;
}

export async function readAgentTasks(
  namespaceSlug: string,
  items: readonly ListedAgent[],
): Promise<{
  taskTitles: Record<string, string>;
  taskHeadlines: Record<string, string>;
  taskDetails: Map<string, TaskDetail>;
}> {
  const taskTitles: Record<string, string> = {};
  const taskHeadlines: Record<string, string> = {};
  const taskDetails = new Map<string, TaskDetail>();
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
  if (!uniqueTasks.size) return { taskTitles, taskHeadlines, taskDetails };
  const resolved = await runBounded(
    [...uniqueTasks.values()],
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
    const headline = trimLine(hit.detail.latest_checkpoint?.headline);
    if (headline) taskHeadlines[hit.entry.cacheKey] = headline;
    taskDetails.set(hit.entry.cacheKey, hit.detail);
  }
  return { taskTitles, taskHeadlines, taskDetails };
}

/** Reads task titles, waiting questions, requests, and disconnect actor names for a page of agents. */
export async function readAgentPageFacts(
  namespaceSlug: string,
  items: readonly ListedAgent[],
  viewerPersonId?: string,
  {
    requests = false,
    failedTasks: includeFailedTasks = requests,
  }: { requests?: boolean; failedTasks?: boolean } = {},
): Promise<AgentPageFacts> {
  if (!items.length) return emptyAgentPageFacts();

  const waitingQuestions: Record<string, string> = {};
  const waitingRequests: Record<string, PersonRequestDetail> = {};
  const actorNames: Record<string, string> = {};

  const waitingAgents = items.filter(
    (item) =>
      item.disconnected === null &&
      (item.status === "waiting_on_you" || item.status === "waiting_on"),
  );
  const waitingAgentIds = new Set(waitingAgents.map(({ id }) => id));
  const waitingOnYou = new Set(
    items
      .filter(
        (item) =>
          item.disconnected === null && item.status === "waiting_on_you",
      )
      .map(({ id }) => id),
  );
  const waitingRows = new Map<string, RequestWireRow>();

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

  const [{ taskTitles, taskDetails }, failedTasks] = await Promise.all([
    readAgentTasks(namespaceSlug, items),
    includeFailedTasks ? readFailedTasks(namespaceSlug, items) : {},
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
          if (!waitingQuestions[agentId]) {
            const line = requestLine(req.words);
            if (line) waitingQuestions[agentId] = line;
          }
          if (waitingOnYou.has(agentId) && !waitingRows.has(agentId)) {
            waitingRows.set(agentId, req);
          }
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

  if (requests && waitingRows.size) {
    const fetched = await runBounded(
      [...waitingRows.entries()],
      async ([agentId, row]) => {
        try {
          const detail = await readRequestDetail(
            namespaceSlug,
            row.id,
            row.space?.slug,
          );
          return { agentId, detail };
        } catch {
          return undefined;
        }
      },
    );
    for (const hit of fetched) {
      if (!hit) continue;
      if (
        isSupportedFocusedRequest(hit.detail) &&
        hit.detail.status === "pending"
      ) {
        waitingRequests[hit.agentId] = hit.detail;
      }
    }
  }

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
    const fetched = await runBounded(fallbackRequests, async (target) => {
      try {
        const detail = await readRequestDetail(
          namespaceSlug,
          target.requestId,
          target.spaceSlug,
        );
        return { agentId: target.agentId, detail };
      } catch {
        return undefined;
      }
    });
    for (const hit of fetched) {
      if (!hit || waitingQuestions[hit.agentId]) continue;
      const agentId = hit.detail.requester_agent_id;
      if (agentId && agentId !== hit.agentId) continue;
      const line = requestLine(hit.detail.words);
      if (line) waitingQuestions[hit.agentId] = line;
      if (
        requests &&
        waitingOnYou.has(hit.agentId) &&
        !waitingRequests[hit.agentId] &&
        isSupportedFocusedRequest(hit.detail) &&
        hit.detail.status === "pending"
      ) {
        waitingRequests[hit.agentId] = hit.detail;
      }
    }
  }

  return {
    taskTitles,
    failedTasks,
    waitingQuestions,
    waitingRequests,
    actorNames,
  };
}

async function readFailedTasks(
  namespace: string,
  items: readonly ListedAgent[],
): Promise<AgentPageFacts["failedTasks"]> {
  const tasks = items.flatMap((item) =>
    !item.disconnected && item.status === "failed" && item.status_task
      ? [item.status_task]
      : [],
  );
  const details = await runBounded(tasks, async (task) => {
    try {
      const detail = await call(readTaskById, {
        namespace,
        task: task.task_id,
      });
      return [
        task.task_id,
        { title: detail.title, reason: detail.failure?.reason ?? undefined },
      ] as const;
    } catch {
      return undefined;
    }
  });
  return Object.fromEntries(details.filter((detail) => detail !== undefined));
}

export async function readRegistryFacts(
  namespace: string,
  page: AgentListPage,
): Promise<AgentPageFacts> {
  const { taskTitles } = await readAgentTasks(namespace, page.items);
  return { ...emptyAgentPageFacts(), taskTitles };
}

/** Disconnected agents sort after live agents, so a live page can hide the entire group. */
export async function withRegistryDisconnections(
  namespace: string,
  page: AgentListPage,
  query: RegistryQuery,
): Promise<AgentListPage> {
  if (!page.next_cursor || query.connection || query.status) return page;
  const items = page.items.filter(({ disconnected }) => !disconnected);
  let cursor: string | undefined;
  do {
    const slice = await call(
      listAgents,
      registryApiInput(
        namespace,
        { ...query, connection: "disconnected" },
        cursor,
      ),
    );
    items.push(...slice.items);
    cursor = slice.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return {
    ...page,
    items,
    next_cursor: page.items.some(({ disconnected }) => disconnected)
      ? null
      : page.next_cursor,
  };
}
