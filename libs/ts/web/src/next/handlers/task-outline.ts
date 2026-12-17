import { readTaskOutline } from "../../api/tasks";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";
import { taskQuery } from "./task-query";

export function GET(request: Request): Promise<Response> {
  return browserRead(request, taskQuery, (query) =>
    call(readTaskOutline, { ...query, limit: 20 }),
  );
}
