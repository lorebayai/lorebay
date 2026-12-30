import { z } from "zod";

import { listKnowledge } from "../../api/knowledge";
import { getNamespace } from "../../api/namespaces";
import { getFile, getRequest, getSpace, getTask } from "../../api/objects";
import { reversalTaskId } from "../../api/requests";
import { searchRecords, type SearchHit } from "../../api/search";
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

const recentBatchMax = 25;

const recentQuerySchema = z.object({
  namespace: liveSlug,
  items: z
    .string()
    .max(recentBatchMax * 100)
    .default(""),
});

const uuidId = z.uuid();
const recentKinds = ["space", "task", "knowledge", "file", "request"] as const;
type RecentKind = (typeof recentKinds)[number];

interface RecentEntry {
  kind: RecentKind;
  spaceId: string;
  id: string;
}

function isValidRecentId(kind: RecentKind, id: string): boolean {
  return kind === "task"
    ? reversalTaskId.safeParse(id).success
    : uuidId.safeParse(id).success;
}

function parseRecentItems(raw: string, limit: number): RecentEntry[] {
  const cap = Math.min(limit, recentBatchMax);
  const out: RecentEntry[] = [];
  for (const part of raw.split(",")) {
    if (!part) continue;
    const [kind, spaceId, id] = part.split(":");
    if (
      !kind ||
      !spaceId ||
      !id ||
      !(recentKinds as readonly string[]).includes(kind) ||
      !uuidId.safeParse(spaceId).success ||
      !isValidRecentId(kind as RecentKind, id)
    )
      continue;
    out.push({ kind: kind as RecentKind, spaceId, id });
    if (out.length >= cap) break;
  }
  return out;
}

interface SpaceMeta {
  id: string;
  slug: string;
  name: string;
  archived: boolean;
}

function toHit(
  kind: RecentKind,
  space: SpaceMeta,
  fields: {
    id: string;
    key: string | null;
    path?: string | null;
    name: string;
  },
): SearchHit {
  return {
    kind,
    id: fields.id,
    key: fields.key,
    path: fields.path ?? null,
    name: fields.name,
    space: { id: space.id, slug: space.slug, name: space.name },
    space_archived: space.archived,
  };
}

function isDenied(error: unknown): boolean {
  return (
    error instanceof WebApiError &&
    (error.status === 403 || error.status === 404)
  );
}

interface KnowledgeMeta {
  id: string;
  key: string | null;
  path: string;
  name: string;
}

/** Traverses knowledge folders by prefix and cursor without recording content reads. */
async function findKnowledgeMeta(
  namespace: string,
  spaceId: string,
  wantedIds: ReadonlySet<string>,
  signal: AbortSignal,
): Promise<{ found: Map<string, KnowledgeMeta>; complete: boolean }> {
  const found = new Map<string, KnowledgeMeta>();
  const visited = new Set<string>([""]);
  const queue: string[] = [""];
  let pages = 0;
  let complete = true;
  while (queue.length > 0 && found.size < wantedIds.size) {
    const prefix = queue.shift();
    if (prefix === undefined) break;
    let cursor: string | undefined;
    do {
      if (pages >= 100) {
        complete = false;
        break;
      }
      pages += 1;
      const res = await call(
        listKnowledge,
        {
          namespace,
          space: spaceId,
          prefix: prefix || undefined,
          limit: 100,
          cursor,
        },
        { signal },
      );
      for (const item of res.items) {
        if (!item.id && item.path.endsWith("/")) {
          const next = item.path.slice(0, -1);
          const key = next.toLowerCase();
          if (next && !visited.has(key)) {
            visited.add(key);
            queue.push(next);
          }
        } else if (item.id && wantedIds.has(item.id)) {
          found.set(item.id, {
            id: item.id,
            key: item.key ?? null,
            path: item.path,
            name: item.name,
          });
        }
      }
      cursor = res.next_cursor ?? undefined;
    } while (cursor && found.size < wantedIds.size);
    if (!complete) break;
  }
  return { found, complete };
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
    const requested = parseRecentItems(raw, getConfig().lists.recentVisits);
    if (!requested.length)
      return { items: [] as SearchHit[], gone: [] as string[] };
    const spaceCache = new Map<string, Promise<SpaceMeta | null>>();
    const loadSpace = (spaceId: string) => {
      let cached = spaceCache.get(spaceId);
      if (!cached) {
        cached = call(
          getSpace,
          { namespace, space: spaceId },
          { signal: request.signal },
        )
          .then((space): SpaceMeta | null =>
            "caller_person" in space
              ? {
                  id: space.id,
                  slug: space.slug,
                  name: space.name,
                  archived:
                    "archived_at" in space && Boolean(space.archived_at),
                }
              : null,
          )
          .catch((error: unknown) => {
            if (isDenied(error)) return null;
            throw error;
          });
        spaceCache.set(spaceId, cached);
      }
      return cached;
    };
    const docIdsBySpace = new Map<string, Set<string>>();
    for (const entry of requested) {
      if (entry.kind !== "knowledge") continue;
      const set = docIdsBySpace.get(entry.spaceId) ?? new Set<string>();
      set.add(entry.id);
      docIdsBySpace.set(entry.spaceId, set);
    }
    const docMetaCache = new Map<
      string,
      Promise<{ found: Map<string, KnowledgeMeta>; complete: boolean }>
    >();
    const loadDocs = (spaceId: string) => {
      let cached = docMetaCache.get(spaceId);
      if (!cached) {
        const wanted = docIdsBySpace.get(spaceId) ?? new Set<string>();
        cached = findKnowledgeMeta(namespace, spaceId, wanted, request.signal);
        docMetaCache.set(spaceId, cached);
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
          items.push(
            toHit("space", space, {
              id: space.id,
              key: null,
              name: space.name,
            }),
          );
        } else if (entry.kind === "task") {
          const task = await call(
            getTask,
            { namespace, space: space.id, task: entry.id },
            { signal: request.signal },
          );
          items.push(
            toHit("task", space, {
              id: task.task_id,
              key: task.key,
              name: task.title,
            }),
          );
        } else if (entry.kind === "knowledge") {
          const { found, complete } = await loadDocs(space.id);
          const doc = found.get(entry.id);
          if (doc) items.push(toHit("knowledge", space, doc));
          else if (complete) gone.push(entry.id);
        } else if (entry.kind === "file") {
          const file = await call(
            getFile,
            { namespace, space: space.id, file: entry.id },
            { signal: request.signal },
          );
          if ("tombstone" in file) gone.push(entry.id);
          else
            items.push(
              toHit("file", space, {
                id: file.id,
                key: file.key,
                name: file.title ?? file.name,
              }),
            );
        } else {
          const req = await call(
            getRequest,
            { namespace, space: space.id, request: entry.id },
            { signal: request.signal },
          );
          const name = req.words?.erased_at
            ? undefined
            : (req.words?.question ??
              req.words?.action ??
              req.target?.title ??
              req.key ??
              undefined);
          if (!name) gone.push(entry.id);
          else
            items.push(
              toHit("request", space, { id: req.id, key: req.key, name }),
            );
        }
      } catch (error) {
        if (isDenied(error)) gone.push(entry.id);
        else throw error;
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
