import { readTaskOutline } from "../../api/tasks";
import { call } from "../../server/caller";
import { taskPage } from "./task-query";

export function GET(request: Request): Promise<Response> {
  return taskPage(request, (query) =>
    call(readTaskOutline, { ...query, limit: 20 }),
  );
}
