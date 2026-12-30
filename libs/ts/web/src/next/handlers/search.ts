import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import {
  getFile,
  getGoal,
  getKnowledge,
  getRequest,
  getSpace,
  getTask,
} from "../../api/objects";
import { searchKinds, searchRecords, type SearchHit } from "../../api/search";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability } from "../../server/frame-counts";
import { requestLocale } from "../../server/request-locale";
import { browserRead } from "./browser-read";
import {
  knowledgeSearchQuery,
  searchKnowledgeEntries,
} from "./knowledge-search";
import { busyResponse, emptyResponse } from "./response";

const querySchema = z.object({
  namespace: liveSlug,
  space: z.uuid().optional(),
  q: z.string().trim().min(1).max(200),
});

const recentQuerySchema = z.object({
  namespace: liveSlug,
  items: z.string().max(4000).default(""),
});

const recentEntrySchema = z.object({
  kind: z.enum(searchKinds),
  spaceId: z.uuid(),
  id: z.uuid(),
});

function parseRecentItems(raw: string, limit: number) {
  const out: z.output<typeof recentEntrySchema>[] = [];
  for (const part of raw.split(",")) {
    if (!part) continue;
    const [kind, spaceId, id] = part.split(":");
    const parsed = recentEntrySchema.safeParse({ kind, spaceId, id });
    if (parsed.success) out.push(parsed.data);
    if (out.length >= limit) break;
  }
  return out;
}

function isDenied(error: unknown): boolean {
  return (
    error instanceof WebApiError &&
    (error.status === 403 || error.status === 404)
  );
}

async function resolveRecent(
  request: Request,
  { namespace, items: raw }: z.output<typeof recentQuerySchema>,
) {
  try {
    const record = await call(getNamespace, { namespace });
    const { restrictedTo } = frameAvailability(
      await readDiscovery(),
      { ...record, permissions: new Set(record.permissions) },
      (await requestLocale(request.headers)) ?? "en",
    );
    if (restrictedTo != null) return emptyResponse(404);
    const limit = getConfig().lists.recentVisits;
    const requested = parseRecentItems(raw, limit);
    if (!requested.length)
      return { items: [] as SearchHit[], gone: [] as string[] };
    const spaceCache = new Map<
      string,
      Promise<{
        id: string;
        slug: string;
        name: string;
        archived: boolean;
      } | null>
    >();
    const loadSpace = (spaceId: string) => {
      let cached = spaceCache.get(spaceId);
      if (!cached) {
        cached = call(
          getSpace,
          { namespace, space: spaceId },
          { signal: request.signal },
        )
          .then((space) => {
            if (!("caller_person" in space)) return null;
            return {
              id: space.id,
              slug: space.slug,
              name: space.name,
              archived: "archived_at" in space && Boolean(space.archived_at),
            };
          })
          .catch((error: unknown) => {
            if (isDenied(error)) return null;
            throw error;
          });
        spaceCache.set(spaceId, cached);
      }
      return cached;
    };
    const items: SearchHit[] = [];
    const gone: string[] = [];
    for (const entry of requested) {
      const space = await loadSpace(entry.spaceId);
      if (!space) {
        gone.push(entry.id);
        continue;
      }
      try {
        if (entry.kind === "space") {
          items.push({
            kind: "space",
            id: space.id,
            key: null,
            path: null,
            name: space.name,
            space: { id: space.id, slug: space.slug, name: space.name },
            space_archived: space.archived,
          });
        } else if (entry.kind === "goal") {
          const goal = await call(
            getGoal,
            { namespace, space: space.id, goal: entry.id },
            { signal: request.signal },
          );
          items.push({
            kind: "goal",
            id: goal.id,
            key: goal.key,
            path: null,
            name: goal.title,
            space: { id: space.id, slug: space.slug, name: space.name },
            space_archived: space.archived,
          });
        } else if (entry.kind === "task") {
          const task = await call(
            getTask,
            { namespace, space: space.id, task: entry.id },
            { signal: request.signal },
          );
          items.push({
            kind: "task",
            id: task.task_id,
            key: task.key,
            path: null,
            name: task.title,
            space: { id: space.id, slug: space.slug, name: space.name },
            space_archived: space.archived,
          });
        } else if (entry.kind === "knowledge") {
          const doc = await call(
            getKnowledge,
            { namespace, space: space.id, entry: entry.id },
            { signal: request.signal },
          );
          if (doc.kind === "deletion") {
            gone.push(entry.id);
            continue;
          }
          items.push({
            kind: "knowledge",
            id: doc.id,
            key: doc.key,
            path: doc.path,
            name: doc.name,
            space: { id: space.id, slug: space.slug, name: space.name },
            space_archived: space.archived,
          });
        } else if (entry.kind === "file") {
          const file = await call(
            getFile,
            { namespace, space: space.id, file: entry.id },
            { signal: request.signal },
          );
          if ("tombstone" in file) {
            gone.push(entry.id);
            continue;
          }
          items.push({
            kind: "file",
            id: file.id,
            key: file.key,
            path: null,
            name: file.title ?? file.name,
            space: { id: space.id, slug: space.slug, name: space.name },
            space_archived: space.archived,
          });
        } else {
          const req = await call(
            getRequest,
            { namespace, space: space.id, request: entry.id },
            { signal: request.signal },
          );
          if (req.words?.erased_at) {
            gone.push(entry.id);
            continue;
          }
          const name =
            req.words?.question ??
            req.words?.action ??
            req.target?.title ??
            req.key;
          if (!name) {
            gone.push(entry.id);
            continue;
          }
          items.push({
            kind: "request",
            id: req.id,
            key: req.key,
            path: null,
            name,
            space: { id: space.id, slug: space.slug, name: space.name },
            space_archived: space.archived,
          });
        }
      } catch (error) {
        if (isDenied(error)) {
          gone.push(entry.id);
          continue;
        }
        throw error;
      }
    }
    return { items, gone };
  } catch (error) {
    if (!(error instanceof WebApiError)) throw error;
    const busy = busyResponse(error);
    if (busy) return busy;
    throw error;
  }
}

async function search(
  request: Request,
  { namespace, space, q }: z.output<typeof querySchema>,
) {
  try {
    const record = await call(getNamespace, { namespace });
    const { restrictedTo } = frameAvailability(
      await readDiscovery(),
      { ...record, permissions: new Set(record.permissions) },
      (await requestLocale(request.headers)) ?? "en",
    );
    // A role held to some pages has no search over records.
    if (restrictedTo != null) return emptyResponse(404);
    return await call(
      searchRecords,
      { namespace, space, q },
      { signal: request.signal },
    );
  } catch (error) {
    if (!(error instanceof WebApiError)) throw error;
    const busy = busyResponse(error);
    if (busy) return busy;
    throw error;
  }
}

export function GET(request: Request): Promise<Response> {
  // One route serves record, knowledge, and recent-visit rechecks, so a Host mounts nothing new.
  const mode = new URL(request.url).searchParams.get("in");
  if (mode === "knowledge")
    return browserRead(
      request,
      knowledgeSearchQuery,
      (query) => searchKnowledgeEntries(request, query),
      "knowledge_search",
    );
  if (mode === "recent")
    return browserRead(
      request,
      recentQuerySchema,
      (query) => resolveRecent(request, query),
      ["search_by_key", "search_by_name"],
    );
  return browserRead(request, querySchema, (query) => search(request, query), [
    "search_by_key",
    "search_by_name",
  ]);
}
