import "server-only";

import {
  getSpaceFile,
  listNamespaceResults,
  listSpaceFiles,
  searchSpaceFiles,
  type FileSearchAnswer,
  type FileSearchSort,
} from "../../api/files";
import { busyResponse } from "../handlers/response";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { isBrowseFileName } from "./files-data";

type Params = { namespace: string; space: string };

async function resolveBrowseFilter(
  query: Params & { task?: string; name?: string; cursor?: string },
): Promise<
  (Params & { task?: string; name?: string; cursor?: string }) | null
> {
  const { name } = query;
  if (!name || isBrowseFileName(name)) return query;
  const slash = name.indexOf("/");
  if (slash > 0) {
    // Task-ID paths such as `<task_id>/<name>` filter browse by owning task.
    const owner = name.slice(0, slash);
    return { ...query, task: query.task ?? owner, name: undefined };
  }
  try {
    const detail = await call(getSpaceFile, {
      namespace: query.namespace,
      space: query.space,
      file: name,
    });
    if (!("id" in detail) || !detail.task) return null;
    if (
      query.task &&
      query.task !== detail.task.key &&
      query.task !== detail.task.task_id
    ) {
      return null;
    }
    return {
      ...query,
      task: detail.task.key,
      name: `${detail.task.key}/${detail.title}`,
    };
  } catch (error) {
    if (error instanceof WebApiError && error.status === 404) return null;
    throw error;
  }
}

export async function readFiles({
  latest,
  ...query
}: Params & {
  task?: string;
  name?: string;
  cursor?: string;
  latest?: "1";
}) {
  const { namespace, space } = query;
  const [listQuery, results] = await Promise.all([
    resolveBrowseFilter(query),
    latest
      ? call(listNamespaceResults, {
          namespace,
          view: "results",
          space_id: space,
          // The API's largest page: a result without a stored file takes a place but draws no card.
          limit: 100,
        })
      : undefined,
  ]);
  const answer = listQuery
    ? await call(listSpaceFiles, {
        ...listQuery,
        limit: getConfig().lists.largeRows,
      })
    : { items: [] as const, next_cursor: null };
  return { ...answer, results: results?.items ?? [], readAt: Date.now() };
}

export async function searchFiles(
  query: Params & {
    q: string;
    sort?: FileSearchSort;
    task?: string;
    name?: string;
    cursor?: string;
  },
): Promise<FileSearchAnswer | Response> {
  try {
    return await call(searchSpaceFiles, {
      ...query,
      limit: getConfig().lists.largeRows,
    });
  } catch (error) {
    const busy = error instanceof WebApiError && busyResponse(error);
    if (busy) return busy;
    throw error;
  }
}
