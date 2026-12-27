import { z } from "zod";

import { readTask, type TaskResult } from "../../api/tasks";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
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
    return {
      task_id: task.task_id,
      files: task.files,
      result: fileSections(task.result),
    };
  }
  let page = task.results;
  while (page) {
    const saved = page.items.find((row) => row.version === version);
    if (saved)
      return {
        task_id: task.task_id,
        files: task.files,
        result: fileSections(saved.result),
      };
    if (!page.next_cursor || page.items.some((row) => row.version < version))
      break;
    ({ results: page } = await call(readTask, {
      ...query,
      include_results: true,
      limit,
      cursor: page.next_cursor,
    }));
  }
  return { task_id: task.task_id, files: task.files, result: null };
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
