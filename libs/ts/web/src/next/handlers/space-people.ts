import { z } from "zod";

import { listMembers } from "../../api/space-members";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { authorizedRole } from "../pages/space-members-data";
import type { spacePeople } from "../pages/tasks-people";
import { browserRead } from "./browser-read";
import { busyResponse } from "./response";

const querySchema = z.object({
  namespace: liveSlug,
  space: z.guid(),
  // The server takes 200 characters and no NUL.
  q: z
    .string()
    .trim()
    .refine((q) => !q.includes("\0") && Array.from(q).length <= 200)
    .optional(),
});

export function GET(request: Request): Promise<Response> {
  return browserRead(request, querySchema, async ({ q, ...scope }) => {
    try {
      const page = await call(
        listMembers,
        { ...scope, kind: "person", q: q || undefined, limit: 100 },
        { signal: request.signal },
      );
      return {
        items: page.items.map((item) => ({
          id: item.person.id,
          username: item.person.username,
          name: item.person.name,
          role: authorizedRole(item),
        })),
        more: page.next_cursor !== null,
      } satisfies z.output<typeof spacePeople>;
    } catch (error) {
      const busy = busyResponse(error);
      if (busy) return busy;
      throw error;
    }
  });
}
