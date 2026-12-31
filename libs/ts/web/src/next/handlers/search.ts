import { scalarLength } from "@lorebay/ui/format";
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
  q: z
    .string()
    .trim()
    .min(1)
    .refine((value) => scalarLength(value) <= 200),
});

const recentBatchMax = 25;

const recentQuerySchema = z.object({
  namespace: liveSlug,
  items: z.string().max(16000).default(""),
});

const uuidId = z.uuid();
const recentKinds = ["space", "task", "knowledge", "file", "request"] as const;
type RecentKind = (typeof recentKinds)[number];

interface RecentEntry {
  kind: RecentKind;
  spaceId: string;
  id: string;
  folder?: string;
}

function isValidRecentId(kind: RecentKind, id: string): boolean {
  return kind === "task"
    ? reversalTaskId.safeParse(id).success
    : uuidId.safeParse(id).success;
}

function decodeFolder(raw: string | undefined): string | undefined {
  if (raw === undefined) return undefined;
  try {
    return decodeURIComponent(raw);
  } catch {
    return undefined;
  }
}

function parseRecentItems(raw: string, limit: number): RecentEntry[] {
  const cap = Math.min(limit, recentBatchMax);
  const out: RecentEntry[] = [];
  for (const part of raw.split(",")) {
    if (!part) continue;
    const [kind, spaceId, id, rawFolder] = part.split(":");
    if (
      !kind ||
      !spaceId ||
      !id ||
      !(recentKinds as readonly string[]).includes(kind) ||
      !uuidId.safeParse(spaceId).success ||
      !isValidRecentId(kind as RecentKind, id)
    )
      continue;
    out.push({
      kind: kind as RecentKind,
      spaceId,
      id,
      folder: decodeFolder(rawFolder),
    });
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

/** Lists only one recorded knowledge folder (at most 3 pages) without recording content reads. */
async function findKnowledgeInFolder(
  namespace: string,
  spaceId: string,
  folder: string,
  wantedIds: ReadonlySet<string>,
  signal: AbortSignal,
): Promise<Map<string, KnowledgeMeta>> {
  const found = new Map<string, KnowledgeMeta>();
  let cursor: string | undefined;
  for (let page = 0; page < 3 && found.size < wantedIds.size; page += 1) {
    let res;
    try {
      res = await call(
        listKnowledge,
        {
          namespace,
          space: spaceId,
          prefix: folder || undefined,
          limit: 100,
          cursor,
        },
        { signal },
      );
    } catch (error) {
      if (
        error instanceof WebApiError &&
        (error.status === 400 || error.status === 422)
      ) {
        return found;
      }
      throw error;
    }
    for (const item of res.items) {
      if (item.id && wantedIds.has(item.id)) {
        found.set(item.id, {
          id: item.id,
          key: item.key ?? null,
          path: item.path,
          name: item.name,
        });
      }
    }
    if (!res.next_cursor) break;
    cursor = res.next_cursor;
  }
  return found;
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
    const docIdsByFolder = new Map<string, Set<string>>();
    for (const entry of requested) {
      if (entry.kind !== "knowledge" || entry.folder === undefined) continue;
      const folderKey = `${entry.spaceId}\0${entry.folder}`;
      const set = docIdsByFolder.get(folderKey) ?? new Set<string>();
      set.add(entry.id);
      docIdsByFolder.set(folderKey, set);
    }
    const docMetaCache = new Map<string, Promise<Map<string, KnowledgeMeta>>>();
    const loadFolder = (spaceId: string, folder: string) => {
      const folderKey = `${spaceId}\0${folder}`;
      let cached = docMetaCache.get(folderKey);
      if (!cached) {
        const wanted = docIdsByFolder.get(folderKey) ?? new Set<string>();
        cached = findKnowledgeInFolder(
          namespace,
          spaceId,
          folder,
          wanted,
          request.signal,
        );
        docMetaCache.set(folderKey, cached);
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
          if (entry.folder === undefined) continue;
          const doc = (await loadFolder(space.id, entry.folder)).get(entry.id);
          if (doc) items.push(toHit("knowledge", space, doc));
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
