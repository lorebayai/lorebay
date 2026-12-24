import { readSpaceViewers, readTaskViewers } from "../../api/outlines";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";
import { checkOutlineReader } from "./outlines";
import { emptyResponse } from "./response";
import { taskQuery } from "./task-query";

const taskScope = taskQuery.omit({ cursor: true });
const spaceScope = taskScope.omit({ task: true });

function malformedEncoding(search: string): boolean {
  try {
    decodeURIComponent(search);
    return false;
  } catch {
    return true;
  }
}

export async function GET(request: Request): Promise<Response> {
  const { search, searchParams } = new URL(request.url);
  if (searchParams.has("task")) {
    return browserRead(
      request,
      taskScope,
      (scope, reader) => {
        checkOutlineReader(request, reader);
        return call(readTaskViewers, scope);
      },
      "presence",
    );
  }

  const lists = searchParams.getAll("ids");
  const malformed = malformedEncoding(search);
  // The upstream caller encodes query values, so use the empty list to authorize malformed input.
  const ids = !malformed && lists.length === 1 ? (lists[0] ?? "") : "";
  const response = await browserRead(
    request,
    spaceScope,
    (scope) => call(readSpaceViewers, { ...scope, ids }),
    "presence",
    ["ids"],
  );
  return malformed && response.status === 422 ? emptyResponse(400) : response;
}
