import { readTaskHistory } from "../../api/tasks";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";
import { taskQuery } from "./task-query";

export function GET(request: Request): Promise<Response> {
  return browserRead(request, taskQuery, async (query) => {
    const { items, next_cursor } = await call(readTaskHistory, {
      ...query,
      limit: 20,
    });
    return { items, next_cursor };
  });
}
