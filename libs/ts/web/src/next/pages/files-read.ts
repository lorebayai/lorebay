import "server-only";

import { listNamespaceResults, listSpaceFiles } from "../../api/files";
import { call } from "../../server/caller";

type Params = { namespace: string; space: string };

export async function readFiles({
  latest,
  space_id,
  ...query
}: Params & {
  space_id: string;
  task?: string;
  name?: string;
  cursor?: string;
  latest?: "1";
}) {
  const { namespace } = query;
  const [answer, results] = await Promise.all([
    call(listSpaceFiles, { ...query, limit: 50 }),
    latest
      ? call(listNamespaceResults, {
          namespace,
          view: "results",
          space_id,
          // The API's largest page: a result without a stored file takes a place but draws no card.
          limit: 100,
        })
      : undefined,
  ]);
  return { ...answer, results: results?.items ?? [], readAt: Date.now() };
}
