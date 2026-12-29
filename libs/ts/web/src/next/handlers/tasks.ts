import { z } from "zod";

import { listTasks, taskGroupNames, taskStates } from "../../api/tasks";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { MAX_LIST_PAGE } from "../../web-settings";
import { apiInput, tasksQuery } from "../pages/tasks-data";
import { browserRead } from "./browser-read";

const querySchema = z.object({
  namespace: liveSlug,
  space: liveSlug,
  group: z.enum(taskGroupNames),
  cursor: z.string().min(1).optional(),
  limit: z
    .string()
    .regex(/^\d+$/u)
    .transform(Number)
    .pipe(z.int().min(1).max(MAX_LIST_PAGE))
    .optional(),
  q: z.string().optional(),
  agent: z.string().optional(),
  person: z.string().optional(),
  goal: z.string().optional(),
  state: z.enum(taskStates).optional(),
  own: z.literal("1").optional(),
});

export function GET(request: Request): Promise<Response> {
  return browserRead(request, querySchema, (query) => {
    const {
      namespace,
      space,
      group,
      cursor,
      limit,
      q,
      agent,
      person,
      goal,
      state,
      own,
    } = query;
    return call(listTasks, {
      namespace,
      space,
      group,
      cursor,
      without_prompt: true,
      ...apiInput(
        tasksQuery({ q, agent, person, goal, state, own }),
        limit ?? getConfig().lists.rows,
      ),
    });
  });
}
