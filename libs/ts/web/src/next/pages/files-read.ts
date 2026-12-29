import "server-only";

import {
  listNamespaceResults,
  listSpaceFiles,
  searchSpaceFiles,
  type FileSearchAnswer,
  type FileSearchSort,
} from "../../api/files";
import { busyResponse } from "../handlers/response";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";

type Params = { namespace: string; space: string };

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
  // Search accepts file IDs and keys without a task prefix, which list refuses.
  const canListWithName = !query.name || query.name.includes("/");
  const [answer, results] = await Promise.all([
    canListWithName
      ? call(listSpaceFiles, { ...query, limit: getConfig().lists.largeRows })
      : { items: [] as const, next_cursor: null },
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
