import { z } from "zod";

import { readTask, type TaskResult } from "../../api/tasks";
import { call } from "../../server/caller";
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
  const task = await call(readTask, {
    ...query,
    include_results: version === undefined ? undefined : true,
    limit: 20,
  });
  if (version === undefined) {
    return { files: task.files, result: fileSections(task.result) };
  }
  let page = task.results;
  while (page) {
    const saved = page.items.find((row) => row.version === version);
    if (saved) return { files: task.files, result: fileSections(saved.result) };
    if (!page.next_cursor || page.items.some((row) => row.version < version))
      break;
    ({ results: page } = await call(readTask, {
      ...query,
      include_results: true,
      limit: 20,
      cursor: page.next_cursor,
    }));
  }
  return { files: task.files, result: null };
}

export type TaskFilesRead = Awaited<ReturnType<typeof readTaskFiles>>;

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    querySchema,
    async ({ view, version, cursor, ...scope }) => {
      if (view === "files") return readTaskFiles(scope, version);
      const { results } = await call(readTask, {
        ...scope,
        cursor,
        include_results: true,
        limit: 20,
      });
      return results;
    },
  );
}
