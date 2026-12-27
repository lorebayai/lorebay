import "server-only";

import { listNamespaceResults, listSpaceFiles } from "../../api/files";
import { call } from "../../server/caller";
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
  const [answer, results] = await Promise.all([
    call(listSpaceFiles, { ...query, limit: getConfig().lists.largeRows }),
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
