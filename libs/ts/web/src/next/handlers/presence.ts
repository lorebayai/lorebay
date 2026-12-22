import { z } from "zod";

import { readSpaceViewers, readTaskViewers } from "../../api/outlines";
import { listMembers } from "../../api/space-members";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";
import { checkOutlineReader } from "./outlines";
import { emptyResponse } from "./response";
import { taskQuery } from "./task-query";

const taskScope = taskQuery.omit({ cursor: true }).extend({
  members: z.literal("1").optional(),
});
const spaceScope = taskScope.omit({ task: true, members: true });

async function viewerMembers(
  scope: z.output<typeof spaceScope>,
  people: readonly string[],
) {
  const pending = new Set(people);
  const members = [];
  const cursors = new Set<string>();
  let cursor: string | undefined;
  while (pending.size) {
    const page = await call(listMembers, { ...scope, limit: 100, cursor });
    for (const { person, role, former } of page.items) {
      if (!former && pending.delete(person.id))
        members.push({ ...person, role });
    }
    cursor = page.next_cursor ?? undefined;
    if (cursor === undefined || cursors.has(cursor)) break;
    cursors.add(cursor);
  }
  return members;
}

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
      async ({ task, members, ...scope }, reader) => {
        checkOutlineReader(request, reader);
        const answer = await call(readTaskViewers, { ...scope, task });
        return members
          ? { ...answer, members: await viewerMembers(scope, answer.people) }
          : answer;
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
