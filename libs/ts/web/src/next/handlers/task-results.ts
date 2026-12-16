import { readTask } from "../../api/tasks";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";
import { taskQuery } from "./task-query";

export function GET(request: Request): Promise<Response> {
  return browserRead(request, taskQuery, async (query) => {
    const { results } = await call(readTask, {
      ...query,
      include_results: true,
      limit: 20,
    });
    return results;
  });
}
