import { readTask } from "../../api/tasks";
import { call } from "../../server/caller";
import { taskPage } from "./task-query";

export function GET(request: Request): Promise<Response> {
  return taskPage(request, async (query) => {
    const { results } = await call(readTask, {
      ...query,
      include_results: true,
      limit: 20,
    });
    return results;
  });
}
