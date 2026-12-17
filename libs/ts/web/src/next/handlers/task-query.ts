import { z } from "zod";

import { taskRef } from "../../api/tasks";
import { liveSlug } from "../../live/scope";

/** One page of a task's record. */
export const taskQuery = z.object({
  namespace: liveSlug,
  space: liveSlug,
  task: taskRef,
  cursor: z.string().min(1).optional(),
});
