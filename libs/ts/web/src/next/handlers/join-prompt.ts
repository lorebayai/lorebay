import { z } from "zod";

import { getJoinPrompt, joinPromptTool } from "../../api/space-settings";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";

const joinPromptQuery = z.object({
  namespace: liveSlug,
  space: liveSlug,
  tool: joinPromptTool,
  connect_step: z.literal("true").optional(),
});

/** Serves one space join-prompt lookup for the signed-in browser session. */
export async function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    joinPromptQuery,
    ({ connect_step: step, ...query }) =>
      call(getJoinPrompt, {
        ...query,
        connect_step: step ? true : undefined,
      }),
    ["space_settings", "my_agents"],
  );
}
