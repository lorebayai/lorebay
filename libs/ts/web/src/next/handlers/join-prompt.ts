import { z } from "zod";

import {
  getAccountJoinPrompt,
  getJoinPrompt,
  joinPromptTool,
} from "../../api/space-settings";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";

const joinSurfaces = [
  "space_settings",
  "my_agents",
  "home",
  "inbox",
  "overview",
] as const;

const joinPromptQuery = z.object({
  namespace: liveSlug,
  space: liveSlug.optional(),
  tool: joinPromptTool.optional(),
  connect_step: z.literal("true").optional(),
  // Sent for a pick or a copy, which make it the tool last used.
  keep: z.literal("true").optional(),
});

/** Serves one join-prompt lookup, for a space or for a person with none. */
export async function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    joinPromptQuery,
    ({ space, connect_step: step, keep, ...query }) => {
      const input = {
        ...query,
        connect_step: step ? true : undefined,
        keep_tool: keep !== undefined,
      };
      return space
        ? call(getJoinPrompt, { ...input, space })
        : call(getAccountJoinPrompt, input);
    },
    ({ space }) => (space ? [...joinSurfaces, "space_pages"] : joinSurfaces),
  );
}
