import { readTask } from "../../api/tasks";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { browserRead } from "./browser-read";
import { taskQuery } from "./task-query";

export function GET(request: Request): Promise<Response> {
  return browserRead(request, taskQuery, async (query) => {
    const task = await call(readTask, {
      ...query,
      include_outline: true,
      limit: getConfig().lists.rows,
    });
    return {
      task_id: task.task_id,
      items: task.outline?.items ?? [],
      next_cursor: task.outline?.next_cursor ?? null,
    };
  });
}
