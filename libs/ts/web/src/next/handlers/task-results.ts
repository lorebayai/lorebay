import { z } from "zod";

import { getSpaceFile } from "../../api/files";
import { readTask, type TaskDetail, type TaskResult } from "../../api/tasks";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { loadTilePreviewMap } from "../../server/preview-grants";
import { browserRead } from "./browser-read";
import { taskQuery } from "./task-query";

const querySchema = taskQuery.extend({
  view: z.literal("files").optional(),
  version: z
    .string()
    .regex(/^[1-9][0-9]*$/u)
    .transform(Number)
    .pipe(z.int().positive())
    .optional(),
});

function fileSections(result: TaskResult | null | undefined) {
  return result && { deliverables: result.deliverables, open: result.open };
}

async function readHiddenRuns(
  query: Omit<z.output<typeof taskQuery>, "cursor">,
  result: TaskResult | null | undefined,
): Promise<{
  hiddenRuns: Record<string, number>;
  hiddenRunsUnavailable: string[];
}> {
  const hiddenRuns: Record<string, number> = {};
  const hiddenRunsUnavailable: string[] = [];
  if (!result) return { hiddenRuns, hiddenRunsUnavailable };
  const files = result.deliverables.flatMap((item) =>
    "id" in item && item.version !== undefined
      ? [{ id: item.id, version: item.version }]
      : [],
  );
  await Promise.all(
    files.map(async ({ id, version }) => {
      const key = `${id}:${String(version)}`;
      try {
        const detail = await call(getSpaceFile, {
          namespace: query.namespace,
          space: query.space,
          file: id,
          v: String(version),
        });
        if ("tombstone" in detail) return;
        if (detail.hidden_runs !== undefined)
          hiddenRuns[key] = detail.hidden_runs;
        else hiddenRunsUnavailable.push(key);
      } catch {
        hiddenRunsUnavailable.push(key);
      }
    }),
  );
  return { hiddenRuns, hiddenRunsUnavailable };
}

function taskPreviewTargets(
  task: TaskDetail,
  result: TaskResult | null | undefined,
) {
  const spaceId = task.space.id;
  const taskTargets = task.files.flatMap((file) =>
    !("link" in file) && file.version_id
      ? [{ spaceId, fileId: file.id, versionId: file.version_id }]
      : [],
  );
  const deliverableTargets = (result?.deliverables ?? []).flatMap((item) =>
    "id" in item && !("link" in item && item.link) && item.version_id
      ? [{ spaceId, fileId: item.id, versionId: item.version_id }]
      : [],
  );
  return [...taskTargets, ...deliverableTargets];
}

async function readTaskFiles(
  query: Omit<z.output<typeof taskQuery>, "cursor">,
  version: number | undefined,
) {
  const limit = getConfig().lists.rows;
  const task = await call(readTask, {
    ...query,
    include_results: version === undefined ? undefined : true,
    limit,
  });
  if (version === undefined) {
    const [{ hiddenRuns, hiddenRunsUnavailable }, previews] = await Promise.all(
      [
        readHiddenRuns(query, task.result),
        loadTilePreviewMap({
          namespaceId: query.namespace,
          items: taskPreviewTargets(task, task.result),
        }),
      ],
    );
    return {
      task_id: task.task_id,
      files: task.files,
      result: fileSections(task.result),
      hidden_runs: hiddenRuns,
      hidden_runs_unavailable: hiddenRunsUnavailable,
      previews_released: previews.previewsReleased,
      tile_previews: previews.entries,
    };
  }
  let page = task.results;
  while (page) {
    const saved = page.items.find((row) => row.version === version);
    if (saved) {
      const [{ hiddenRuns, hiddenRunsUnavailable }, previews] =
        await Promise.all([
          readHiddenRuns(query, saved.result),
          loadTilePreviewMap({
            namespaceId: query.namespace,
            items: taskPreviewTargets(task, saved.result),
          }),
        ]);
      return {
        task_id: task.task_id,
        files: task.files,
        result: fileSections(saved.result),
        hidden_runs: hiddenRuns,
        hidden_runs_unavailable: hiddenRunsUnavailable,
        previews_released: previews.previewsReleased,
        tile_previews: previews.entries,
      };
    }
    if (!page.next_cursor || page.items.some((row) => row.version < version))
      break;
    ({ results: page } = await call(readTask, {
      ...query,
      include_results: true,
      limit,
      cursor: page.next_cursor,
    }));
  }
  const previews = await loadTilePreviewMap({
    namespaceId: query.namespace,
    items: taskPreviewTargets(task, null),
  });
  return {
    task_id: task.task_id,
    files: task.files,
    result: null,
    hidden_runs: {} as Record<string, number>,
    hidden_runs_unavailable: [] as string[],
    previews_released: previews.previewsReleased,
    tile_previews: previews.entries,
  };
}

export type TaskFilesRead = Awaited<ReturnType<typeof readTaskFiles>>;

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    querySchema,
    async ({ view, version, cursor, ...scope }) => {
      if (view === "files") return readTaskFiles(scope, version);
      const task = await call(readTask, {
        ...scope,
        cursor,
        include_results: true,
        limit: getConfig().lists.rows,
      });
      return {
        task_id: task.task_id,
        items: task.results?.items ?? [],
        next_cursor: task.results?.next_cursor ?? null,
      };
    },
  );
}
