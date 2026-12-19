import { z } from "zod";

import { getJoinPrompt, joinPromptTool } from "../../api/space-settings";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";

const joinPromptQuery = z.object({
  namespace: liveSlug,
  space: liveSlug,
  tool: joinPromptTool,
});

/** Serves one space join-prompt lookup for the signed-in browser session. */
export async function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    joinPromptQuery,
    (query) => call(getJoinPrompt, query),
    ["space_settings", "my_agents"],
  );
}
